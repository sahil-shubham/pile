//! What the picker's choices do to the window (`quick_open`): open a file, make a note, put the
//! page back as it was, rename it. Also opening the picker on the page's history (⌘⇧H) and for
//! renaming it.

use std::path::PathBuf;

use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, Focusable, Window};
use pile_core::time::now;

use super::{Lasts, Pad, Shown};
use crate::quick_open::{QuickOpen, QuickOpenEvent};
use crate::touch;

/// Said when there's no file yet to have a history or a name.
const NOTHING_YET: &str = "Nothing written here yet";

impl Pad {
    /// Shows `panel` over the page with the keys in it, and does what's chosen in it.
    pub(super) fn show_picker(
        &mut self,
        panel: Entity<QuickOpen>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sub = cx.subscribe_in(
            &panel,
            window,
            |this, _, event: &QuickOpenEvent, window, cx| {
                this.close_quick_open(window, cx);
                match event {
                    QuickOpenEvent::Open {
                        path,
                        line,
                        new_window: false,
                    } => this.open_here(path.clone(), *line, window, cx),
                    QuickOpenEvent::Open {
                        path,
                        line,
                        new_window: true,
                    } => this.open_in_new_window(path.clone(), *line, cx),
                    QuickOpenEvent::Create { path } => {
                        if this.make_note(path, cx) {
                            this.open_here(path.clone(), None, window, cx);
                        }
                    }
                    QuickOpenEvent::Restore { body, when } => this.restore(body, when, window, cx),
                    QuickOpenEvent::Rename { to } => this.rename_to(to.clone(), window, cx),
                    QuickOpenEvent::Dismiss => {}
                }
                cx.notify();
            },
        );
        self._overlays.push(sub);
        panel.read(cx).focus_handle(cx).focus(window, cx);
        // Focus alone brings up no keyboard on a phone; a tap would. The picker is for typing.
        if touch::enabled(cx) {
            window.request_virtual_keyboard();
        }
        self.quick_open = Some(panel);
        cx.notify();
    }

    /// ⌘⇧H: the page's history in the picker. What's typed so far goes to the writer first, so
    /// it's there by the time the history is read off the UI thread (the page never waits on the
    /// disk; at worst the newest moment is the text on screen, which restoring leaves as it is).
    pub(super) fn show_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.path().filter(|path| path.is_file()) else {
            self.say(NOTHING_YET, Lasts::Briefly, cx);
            return;
        };
        self.flush(cx);
        let (pile, current, kept) = (self.pile.clone(), self.body(cx), self.kept);
        let panel = cx.new(|cx| QuickOpen::history(path, pile, current, kept, window, cx));
        self.show_picker(panel, window, cx);
    }

    /// Puts the page's body back to `body`, as one edit of yours: ⌘Z takes it back, and the
    /// history records it. Only what differs is replaced, so the rest keeps its ages and thread
    /// places. The caret goes where the two first differ.
    fn restore(&mut self, body: &str, when: &str, _window: &mut Window, cx: &mut Context<Self>) {
        if self.writer.is_none() {
            self.say(
                "This page is read-only here, so it can't be restored",
                Lasts::UntilTyping,
                cx,
            );
            return;
        }
        let now = self.body(cx);
        if body == now {
            return;
        }
        let mut at = now
            .bytes()
            .zip(body.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        while !body.is_char_boundary(at) || !now.is_char_boundary(at) {
            at -= 1;
        }
        let mut same_end = now[at..]
            .bytes()
            .rev()
            .zip(body[at..].bytes().rev())
            .take_while(|(a, b)| a == b)
            .count();
        while !now.is_char_boundary(now.len() - same_end)
            || !body.is_char_boundary(body.len() - same_end)
        {
            same_end -= 1;
        }
        let start = self.body_start(cx);
        let range = start + at..start + now.len() - same_end;
        let with = &body[at..body.len() - same_end];
        let caret = start + at;
        self.edit(range, with, caret..caret, pile_markdown::UserEvent::Input(pile_markdown::Input::Type), cx);
        self.say(
            format!("Restored the page as it was {when}. ⌘Z takes it back."),
            Lasts::Briefly,
            cx,
        );
    }

    /// File → Rename…: the picker, holding the file's name to type over. Day pages keep their
    /// date.
    pub(super) fn rename_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = match &self.shown {
            Some(Shown::File(path)) if self.pile.day_of(path).is_none() => path.clone(),
            Some(_) if self.path().is_some_and(|p| self.pile.day_of(&p).is_some()) => {
                self.say("Day pages are named by their date", Lasts::Briefly, cx);
                return;
            }
            _ => return,
        };
        if !path.is_file() {
            self.say(NOTHING_YET, Lasts::Briefly, cx);
            return;
        }
        let panel = cx.new(|cx| QuickOpen::rename(path, window, cx));
        self.show_picker(panel, window, cx);
    }

    /// Renames the page shown to `to`: its writer lets go of the file, the file moves with its
    /// history (`doc::move_page`, which never replaces a file), and it opens again at the same
    /// caret. Links to the old name stay as they are.
    fn rename_to(&mut self, to: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Shown::File(from)) = self.shown.clone() else {
            return;
        };
        let caret = self.body_caret(cx);
        self.close_doc(cx);
        let (open, notice): (PathBuf, Option<gpui_kit::SharedString>) =
            match pile_core::doc::move_page(&from, &to, &self.pile, &now()) {
                Ok(true) => (to, None),
                Ok(false) => (from.clone(), Some("A file has that name already".into())),
                Err(error) => (
                    from.clone(),
                    Some(format!("Couldn't rename this page: {error}").into()),
                ),
            };
        if open != from {
            let (old, new) = (Shown::File(from.clone()), Shown::File(open.clone()));
            for shown in self.back.iter_mut().chain(self.forward.iter_mut()) {
                if *shown == old {
                    *shown = new.clone();
                }
            }
            self.carets.remove(&old);
            // Not the old name's: `load` keeps the caret of what it leaves.
            self.shown = None;
        }
        self.carets.insert(Shown::File(open.clone()), caret);
        self.load(Some(Shown::File(open)), window, cx);
        if let Some(notice) = notice {
            self.say(notice, Lasts::UntilTyping, cx);
        }
    }
}
