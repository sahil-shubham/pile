//! pile patch: the document text UIKit's keyboard sees, and what its edits of that text mean.
//!
//! The iOS window's hidden `GPUITextInputView` (a `UITextView`) is the first responder every keyboard
//! talks to. Upstream it held only the current composition and was emptied after each commit, so
//! autocorrect, predictive text and dictation had no words to look at: autocorrect was switched off,
//! suggestions could only insert, and dictation could only append (`docs/research/editor-core/e4/
//! ime.md` §5.1). Now the view holds a window of the real document — the app's editable range (pile:
//! the block the caret is in, `text_input_editable_range`), at most [`CONTEXT`] UTF-16 units each side
//! of the selection — with the app's selection, the way gpui-pre-web's `ime_mirror.rs` keeps a hidden
//! `<textarea>` (gpui-pre-web 0.3.8, `src/ime_mirror.rs:1-40`, `:332-441`).
//!
//! UIKit edits that text natively; [`Mirror::import`] diffs it against the last state the app and the
//! view agreed on and turns the difference into input-handler calls ([`Call`]): typing at the
//! selection stays typing (the app's auto-pair and undo grouping apply), a replacement anywhere else
//! (autocorrect, a predictive pick, dictation) names its document range, a composition stays a
//! composition. The app's own changes come back through [`Mirror::preferred_window`] and
//! [`Mirror::plan`]: the view is rewritten only when it no longer matches the document, because every
//! write restarts the keyboard's model of the field (the web mirror's rule, `ime_mirror.rs:320-331`).
//!
//! Pure and std-only, so it is tested without UIKit or GPUI:
//! `rustc --edition 2024 --test vendor/gpui-mobile/src/ime_mirror.rs -o /tmp/ime_mirror && /tmp/ime_mirror`
//! (the crate's own `cargo test` can't run from pile's workspace: it is a patched dependency with
//! dev-dependencies, which cargo refuses to test).
//!
//! All offsets are UTF-16 code units, as UIKit's `NSRange` and GPUI's input handler count them.
//! "Window" offsets are relative to [`Mirror::start`]; "document" offsets are the handler's.

use std::ops::Range;

/// UTF-16 units of document text mirrored on each side of the selection (gpui-pre-web uses 512: what
/// keyboards read is sentence-scale, and every rewrite costs the whole window).
pub const CONTEXT: usize = 512;

/// A caret this close to the window's edge (and not at the editable range's edge) recenters the window
/// (gpui-pre-web's `MIN_EDGE_CHARS`): more than a long word plus autocorrect's lookback.
pub const MIN_EDGE: usize = 64;

/// What the native view holds after UIKit edited it.
#[derive(Clone, Debug)]
pub struct Native<'a> {
    pub text: &'a [u16],
    pub selection: Range<usize>,
    /// UIKit's marked text, if a composition is open.
    pub marked: Option<Range<usize>>,
}

/// Which `UITextInput` entry point made the edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// `insertText:`, `setMarkedText:…`, `replaceRange:withText:`, `unmarkText`, or a change only the
    /// text view's delegate saw (dictation results, the keyboard moving the caret).
    Edit,
    /// `deleteBackward` outside a composition: the app's Backspace, not a raw deletion, so its rules
    /// apply (a list item's marker, joining blocks).
    DeleteBackward,
    /// An edit UIKit applied while the view was being written (a keystroke the out-of-process keyboard sent
    /// before it learnt of the write). It was made against the keyboard's older view of the text, so a plain
    /// insertion is taken as typing at the app's caret, where the keyboard meant it, not at the stale offset it
    /// landed on (found by `EditorDemoUITests.testReturnContinuesAListInTheEditor`: after a list continuation the
    /// next letters landed before the new `- `).
    Nested,
}

/// One input-handler call. Ranges are document UTF-16 ranges; `None` means "the marked text, else the
/// selection", the handler's own fallback, which is what a keyboard typing at the caret means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    /// `replace_text_in_range(None, text)`: typed at the selection.
    Type(String),
    /// The keyboard's Return: an `enter` key down first, a newline only if nothing takes it.
    Return,
    /// A `backspace` key down.
    Backspace,
    /// `replace_text_in_range(Some(range), text)`: an edit away from the selection (autocorrect,
    /// predictive text, dictation). `replaced` is the text the keyboard saw there; the window checks the
    /// app still has it before applying, and drops the edit (the next sync shows the keyboard the app's
    /// text) rather than replace something the keyboard never saw.
    Replace { range: Range<usize>, text: String, replaced: String },
    /// `replace_text_in_range(range, text)` then `unmark_text()`: the composition ends as `text`.
    Commit { range: Option<Range<usize>>, text: String },
    /// `replace_and_mark_text_in_range(None, "", None)`: the composition is withdrawn.
    Cancel,
    /// `replace_and_mark_text_in_range(range, text, Some(selected))`, `selected` relative to `text`.
    Mark { range: Option<Range<usize>>, text: String, selected: Range<usize> },
    /// `set_selected_text_range(range)`: the keyboard moved the caret (the space bar's trackpad).
    Select(Range<usize>),
}

/// What [`Mirror::plan`] decided the view needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncPlan {
    /// The view already shows the document and the selection.
    Keep,
    /// Same text; move the native selection (window offsets).
    Select(Range<usize>),
    /// Write the text and the selection (window offsets).
    Rewrite { start: usize, text: Vec<u16>, selection: Range<usize> },
    /// The keyboard is composing against text the app no longer has there: an external edit ended or
    /// moved the app's composition, or the app committed it itself (a newline in the marked text, say).
    /// End the native composition without forwarding it, then write as `Rewrite` does. Forwarding the
    /// keyboard's next composition step instead would replace text at stale offsets.
    Rebase { start: usize, text: Vec<u16>, selection: Range<usize> },
}

/// The state the app and the native view last agreed on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mirror {
    /// The document offset of `text[0]`.
    pub start: usize,
    pub text: Vec<u16>,
    /// The native selection (window offsets).
    pub selection: Range<usize>,
    /// The range the app was told is marked (window offsets). Usually UIKit's marked range; wider when
    /// an edit spilled past it, so commits replace exactly what the app holds as marked.
    pub marked: Option<Range<usize>>,
}

/// The changed span between two texts: `old[start..old_end]` became `new[start..new_end]`, and both
/// texts agree before `start` and after the ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Diff {
    start: usize,
    old_end: usize,
    new_end: usize,
}

impl Diff {
    fn between(old: &[u16], new: &[u16]) -> Diff {
        let mut start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        // Never split a surrogate pair: an edit that changes an emoji's low half changes all of it.
        if start > 0 && is_high_surrogate(old[start - 1]) {
            start -= 1;
        }
        let max_suffix = old.len().min(new.len()) - start;
        let mut suffix = old.iter().rev().zip(new.iter().rev()).take(max_suffix).take_while(|(a, b)| a == b).count();
        if suffix > 0 && is_low_surrogate(old[old.len() - suffix]) {
            suffix -= 1;
        }
        Diff { start, old_end: old.len() - suffix, new_end: new.len() - suffix }
    }

    fn is_empty(&self) -> bool {
        self.start == self.old_end && self.start == self.new_end
    }

    /// Moves the span left, while it stays a valid description of the same edit, until it starts at or before
    /// `target` (the selection the keyboard edited at). Inside a run of equal units the longest common prefix puts
    /// an edit at the run's far end: a Return typed after `- two` in "- two\n\n" would otherwise read as a newline
    /// inserted after the blank line, away from the caret, and land there as a replacement instead of the Enter key
    /// (found by `EditorDemoUITests.testReturnContinuesAListInTheEditor`).
    fn slide_left_to(&mut self, target: usize, old: &[u16], new: &[u16]) {
        while self.start > target {
            let (before, old_last) = (old[self.start - 1], self.old_end.checked_sub(1).map(|i| old[i]));
            let new_last = self.new_end.checked_sub(1).map(|i| new[i]);
            let deleted_rotates = self.old_end == self.start || old_last == Some(before);
            let inserted_rotates = self.new_end == self.start || new_last == Some(before);
            if !deleted_rotates || !inserted_rotates || is_high_surrogate(before) || is_low_surrogate(before) {
                return;
            }
            self.start -= 1;
            self.old_end -= 1;
            self.new_end -= 1;
        }
    }

    /// Widens the span to hold `r` (old-text offsets). Valid because the texts agree outside the span.
    fn cover_old(&mut self, r: &Range<usize>) {
        self.start = self.start.min(r.start);
        if r.end > self.old_end {
            self.new_end += r.end - self.old_end;
            self.old_end = r.end;
        }
    }

    /// Widens the span to hold `r` (new-text offsets).
    fn cover_new(&mut self, r: &Range<usize>) {
        self.start = self.start.min(r.start);
        if r.end > self.new_end {
            self.old_end += r.end - self.new_end;
            self.new_end = r.end;
        }
    }
}

fn is_high_surrogate(u: u16) -> bool {
    (0xD800..0xDC00).contains(&u)
}

fn is_low_surrogate(u: u16) -> bool {
    (0xDC00..0xE000).contains(&u)
}

fn string(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

fn shift(r: &Range<usize>, by: usize) -> Range<usize> {
    r.start + by..r.end + by
}

impl Mirror {
    /// Turns UIKit's edit of the view into handler calls, and takes the view's state as the new
    /// baseline (the view is what the keyboard expects; echoing a write back would restart it).
    pub fn import(&mut self, native: Native<'_>, cause: Cause) -> Vec<Call> {
        let new = native.text;
        let mut diff = Diff::between(&self.text, new);
        diff.slide_left_to(self.selection.start, &self.text, new);
        let doc = |r: Range<usize>| shift(&r, self.start);
        let was = self.marked.clone();
        let calls = match (&was, &native.marked) {
            (None, None) if cause == Cause::DeleteBackward => vec![Call::Backspace],
            (None, None) if diff.is_empty() => {
                if native.selection != self.selection {
                    vec![Call::Select(doc(native.selection.clone()))]
                } else {
                    Vec::new()
                }
            }
            (None, None) => {
                let text = string(&new[diff.start..diff.new_end]);
                let replaced = diff.start..diff.old_end;
                let typed = !text.is_empty() && (replaced == self.selection || (cause == Cause::Nested && replaced.is_empty()));
                if typed {
                    if text == "\n" { vec![Call::Return] } else { vec![Call::Type(text)] }
                } else {
                    vec![Call::Replace { replaced: string(&self.text[replaced.clone()]), range: doc(replaced), text }]
                }
            }
            (Some(marked), None) => {
                diff.cover_old(marked);
                let text = string(&new[diff.start..diff.new_end]);
                let replaced = diff.start..diff.old_end;
                if text.is_empty() && replaced == *marked {
                    vec![Call::Cancel]
                } else {
                    let range = (replaced != *marked).then(|| doc(replaced));
                    vec![Call::Commit { range, text }]
                }
            }
            (was, Some(mk)) => {
                diff.cover_new(mk);
                if let Some(m) = was {
                    diff.cover_old(m);
                }
                let replaced = diff.start..diff.old_end;
                // The handler's fallback range is the marked text, or the selection without one.
                let fallback = was.clone().unwrap_or(self.selection.clone());
                let range = (replaced != fallback).then(|| doc(replaced.clone()));
                let marked_text = string(&new[mk.clone()]);
                let selected = native.selection.start.clamp(mk.start, mk.end) - mk.start
                    ..native.selection.end.clamp(mk.start, mk.end) - mk.start;
                if diff.start == mk.start && diff.new_end == mk.end {
                    vec![Call::Mark { range, text: marked_text, selected }]
                } else {
                    // UIKit committed text around the new marked text in one step (Pinyin taking its
                    // first word, Korean finishing a syllable): commit that first, then mark the rest
                    // where it sits, so the app never holds committed text as marked.
                    let mut committed = new[diff.start..mk.start].to_vec();
                    committed.extend_from_slice(&new[mk.end..diff.new_end]);
                    let commit = if was.is_some() {
                        Call::Commit { range, text: string(&committed) }
                    } else {
                        // No composition to end: name the range, so nothing auto-pairs.
                        Call::Replace {
                            replaced: string(&self.text[replaced.clone()]),
                            range: doc(replaced),
                            text: string(&committed),
                        }
                    };
                    let at = self.start + mk.start;
                    vec![commit, Call::Mark { range: Some(at..at), text: marked_text, selected }]
                }
            }
        };
        self.text = new.to_vec();
        self.selection = native.selection;
        self.marked = native.marked;
        calls
    }

    /// The document range the view should mirror for the app's `selection` within `editable` (the
    /// whole document when the app names none): the current window while it still holds the selection
    /// with room on both sides, else one recentered on it. Keeping the window keeps the view unwritten.
    /// While a composition is open the window is the current one, whatever the selection: that is what
    /// [`Mirror::plan`] must compare against to tell whether the composition is still the app's.
    pub fn preferred_window(&self, selection: &Range<usize>, editable: Option<&Range<usize>>) -> Range<usize> {
        if self.marked.is_some() && !self.text.is_empty() {
            return self.start..self.start + self.text.len();
        }
        let bounds = editable.cloned().unwrap_or(0..usize::MAX);
        let current = self.start..self.start + self.text.len();
        let inside = bounds.start <= current.start && current.end <= bounds.end;
        let holds = current.start <= selection.start && selection.end <= current.end;
        let room_before = selection.start - current.start.min(selection.start) >= MIN_EDGE || current.start == bounds.start;
        let room_after = current.end.saturating_sub(selection.end) >= MIN_EDGE || current.end == bounds.end;
        if !self.text.is_empty() && inside && holds && room_before && room_after {
            return current;
        }
        let start = selection.start.saturating_sub(CONTEXT).max(bounds.start);
        let end = selection.end.saturating_add(CONTEXT).min(bounds.end).max(start);
        start..end
    }

    /// What the view needs so it shows `text` (the document from `start`) with the app's `selection`
    /// (document offsets) and marked range `app_marked`. While a composition is open nothing is written
    /// as long as the app still holds the same composition over the same text (the keyboard owns the
    /// view then, and the app's state follows it); once it doesn't, the composition is rebased.
    pub fn plan(&self, start: usize, text: &[u16], selection: &Range<usize>, app_marked: Option<&Range<usize>>) -> SyncPlan {
        let clamp = |p: usize| p.saturating_sub(start).min(text.len());
        let local = clamp(selection.start)..clamp(selection.end);
        if let Some(marked) = &self.marked {
            let in_step =
                start == self.start && text == self.text.as_slice() && app_marked == Some(&shift(marked, self.start));
            return if in_step {
                SyncPlan::Keep
            } else {
                SyncPlan::Rebase { start, text: text.to_vec(), selection: local }
            };
        }
        if start == self.start && text == self.text.as_slice() {
            if local == self.selection { SyncPlan::Keep } else { SyncPlan::Select(local) }
        } else {
            SyncPlan::Rewrite { start, text: text.to_vec(), selection: local }
        }
    }

    /// Records what was written to the view.
    pub fn adopt(&mut self, start: usize, text: Vec<u16>, selection: Range<usize>) {
        self.start = start;
        self.text = text;
        self.selection = selection;
        self.marked = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    /// A mirror of `text` at document offset `start`, with `|` for the caret or `[..]` for a selection.
    fn mirror(start: usize, shown: &str) -> Mirror {
        let (text, selection) = parse(shown);
        Mirror { start, text, selection, marked: None }
    }

    /// `shown` with `|` or `[..]` (selection) and `{..}` (marked) removed; ranges in UTF-16.
    fn parse_marked(shown: &str) -> (Vec<u16>, Range<usize>, Option<Range<usize>>) {
        let mut text = Vec::new();
        let (mut sel, mut sel_start, mut mk_start, mut marked) = (None, None, None, None);
        for c in shown.chars() {
            match c {
                '|' => sel = Some(text.len()..text.len()),
                '[' => sel_start = Some(text.len()),
                ']' => sel = Some(sel_start.unwrap()..text.len()),
                '{' => mk_start = Some(text.len()),
                '}' => marked = Some(mk_start.unwrap()..text.len()),
                c => text.extend(c.encode_utf16(&mut [0; 2]).iter()),
            }
        }
        (text, sel.expect("a caret or selection"), marked)
    }

    fn parse(shown: &str) -> (Vec<u16>, Range<usize>) {
        let (text, sel, _) = parse_marked(shown);
        (text, sel)
    }

    /// Imports UIKit's state `shown` as an edit.
    fn edit(m: &mut Mirror, shown: &str) -> Vec<Call> {
        let (text, selection, marked) = parse_marked(shown);
        m.import(Native { text: &text, selection, marked }, Cause::Edit)
    }

    fn ty(s: &str) -> Call {
        Call::Type(s.into())
    }

    fn rep(range: Range<usize>, text: &str, replaced: &str) -> Call {
        Call::Replace { range, text: text.into(), replaced: replaced.into() }
    }

    #[test]
    fn a_keystroke_that_lands_during_a_write_is_typed_at_the_apps_caret() {
        // Return continued a list in the app ("- two\n- "); the sync wrote that with the caret after "- ", but the
        // keyboard's "t" was already on its way and landed where its caret had been, before the "- ".
        let mut m = mirror(61, "- two\n|");
        let SyncPlan::Rewrite { start, text, selection } = m.plan(61, &u("- two\n- "), &(69..69), None) else { panic!() };
        m.adopt(start, text, selection);
        let (text, selection) = parse("- two\nt|- ");
        assert_eq!(m.import(Native { text: &text, selection, marked: None }, Cause::Nested), vec![ty("t")]);
        // Not a plain insertion: still named, with what the keyboard saw there.
        let mut m = mirror(0, "ab|");
        let (text, selection) = parse("xb|");
        assert_eq!(m.import(Native { text: &text, selection, marked: None }, Cause::Nested), vec![rep(0..1, "x", "a")]);
    }

    #[test]
    fn typing_at_the_caret_is_typing() {
        let mut m = mirror(100, "ab|");
        assert_eq!(edit(&mut m, "abc|"), vec![ty("c")]);
        assert_eq!(m.text, u("abc"));
        assert_eq!(m.selection, 3..3);
        // Over a selection: the selection is what typing replaces.
        let mut m = mirror(0, "a[bc]d");
        assert_eq!(edit(&mut m, "ax|d"), vec![ty("x")]);
    }

    #[test]
    fn return_is_the_enter_key() {
        let mut m = mirror(0, "- a|");
        assert_eq!(edit(&mut m, "- a\n|"), vec![Call::Return]);
        // In a run of equal characters the edit is placed at the caret, not at the run's end.
        let mut m = mirror(61, "- one\n- two|\n\n");
        assert_eq!(edit(&mut m, "- one\n- two\n|\n\n"), vec![Call::Return]);
        let mut m = mirror(0, "aa|aa");
        assert_eq!(edit(&mut m, "aaa|aa"), vec![ty("a")]);
    }

    #[test]
    fn delete_backward_is_the_backspace_key_even_at_the_block_start() {
        let mut m = mirror(10, "|ab");
        let (text, selection) = parse("|ab");
        assert_eq!(m.import(Native { text: &text, selection, marked: None }, Cause::DeleteBackward), vec![Call::Backspace]);
        let mut m = mirror(10, "ab|");
        let (text, selection) = parse("a|");
        assert_eq!(m.import(Native { text: &text, selection, marked: None }, Cause::DeleteBackward), vec![Call::Backspace]);
        assert_eq!(m.text, u("a"));
    }

    #[test]
    fn autocorrect_names_the_word_it_replaces_and_leaves_the_caret_to_the_app() {
        // "teh |" → "the |": the edit is before the caret, so it names its document range (ime.md §6.7).
        let mut m = mirror(40, "teh |");
        assert_eq!(edit(&mut m, "the |"), vec![rep(41..43, "he", "eh")]);
    }

    #[test]
    fn dictation_and_predictive_replacements_name_their_range() {
        // "hello wrld|" → "hello world|": the minimal change, inside the word (ime.md §6.6).
        let mut m = mirror(0, "hello wrld|");
        assert_eq!(edit(&mut m, "hello world|"), vec![rep(7..7, "o", "")]);
        // The caret elsewhere: still a range, never typing at the caret.
        let mut m = mirror(0, "hello| wrld");
        assert_eq!(edit(&mut m, "hello| world"), vec![rep(7..7, "o", "")]);
        // A predictive pick that rewrites the whole word before the caret.
        let mut m = mirror(5, "I am goi|");
        assert_eq!(edit(&mut m, "I am going |"), vec![ty("ng ")]);
        let mut m = mirror(5, "I am gp|");
        assert_eq!(edit(&mut m, "I am going |"), vec![rep(11..12, "oing ", "p")]);
    }

    #[test]
    fn an_edit_never_splits_a_surrogate_pair() {
        // 😀 and 😃 share their high surrogate; the change is the whole emoji.
        let mut m = mirror(0, "a😀|");
        assert_eq!(edit(&mut m, "a😃|"), vec![rep(1..3, "😃", "😀")]);
    }

    #[test]
    fn the_keyboard_moving_the_caret_selects() {
        let mut m = mirror(20, "abc|");
        assert_eq!(edit(&mut m, "a|bc"), vec![Call::Select(21..21)]);
        assert_eq!(edit(&mut m, "a|bc"), vec![]);
    }

    #[test]
    fn japanese_composition_marks_then_commits() {
        // ime.md §6.1 as UIKit edits the view: each step marks the whole marked text, by the fallback.
        let mut m = mirror(100, "ab|");
        assert_eq!(edit(&mut m, "ab{n|}"), vec![Call::Mark { range: None, text: "n".into(), selected: 1..1 }]);
        assert_eq!(edit(&mut m, "ab{に|}"), vec![Call::Mark { range: None, text: "に".into(), selected: 1..1 }]);
        assert_eq!(edit(&mut m, "ab{にほん|}"), vec![Call::Mark { range: None, text: "にほん".into(), selected: 3..3 }]);
        // Candidate: the clause is selected.
        assert_eq!(edit(&mut m, "ab{[日本]}"), vec![Call::Mark { range: None, text: "日本".into(), selected: 0..2 }]);
        assert_eq!(edit(&mut m, "ab二本|"), vec![Call::Commit { range: None, text: "二本".into() }]);
        assert_eq!(m.marked, None);
        // Nothing more to do: the commit is the baseline.
        assert_eq!(edit(&mut m, "ab二本|"), vec![]);
    }

    #[test]
    fn a_composition_over_a_selection_replaces_it() {
        let mut m = mirror(0, "a[bc]d");
        assert_eq!(edit(&mut m, "a{か|}d"), vec![Call::Mark { range: None, text: "か".into(), selected: 1..1 }]);
        // Away from the selection (reconversion of committed text): the range is named.
        let mut m = mirror(0, "ab日本|");
        assert_eq!(edit(&mut m, "ab{にほん|}"), vec![Call::Mark { range: Some(2..4), text: "にほん".into(), selected: 3..3 }]);
    }

    #[test]
    fn a_withdrawn_composition_cancels() {
        let mut m = mirror(0, "ab|");
        edit(&mut m, "ab{か|}");
        assert_eq!(edit(&mut m, "ab|"), vec![Call::Cancel]);
    }

    #[test]
    fn pinyin_partial_commit_commits_then_marks_the_rest() {
        let mut m = mirror(0, "|");
        edit(&mut m, "{zhong guo|}");
        assert_eq!(
            edit(&mut m, "中{guo|}"),
            vec![Call::Commit { range: None, text: "中".into() }, Call::Mark { range: Some(1..1), text: "guo".into(), selected: 3..3 }]
        );
        assert_eq!(m.marked, Some(1..4));
        assert_eq!(edit(&mut m, "中国|"), vec![Call::Commit { range: None, text: "国".into() }]);
    }

    #[test]
    fn korean_next_syllable_commits_the_last_one() {
        // ime.md §6.3: 한 is committed and ㄱ starts the next syllable, whichever way UIKit does it.
        let mut m = mirror(0, "|");
        edit(&mut m, "{ㅎ|}");
        edit(&mut m, "{한|}");
        assert_eq!(
            edit(&mut m, "한{ㄱ|}"),
            vec![Call::Commit { range: None, text: "한".into() }, Call::Mark { range: Some(1..1), text: "ㄱ".into(), selected: 1..1 }]
        );
        // Or as two steps: the commit, then a fresh composition at the caret.
        let mut m = mirror(0, "|");
        edit(&mut m, "{한|}");
        assert_eq!(edit(&mut m, "한|"), vec![Call::Commit { range: None, text: "한".into() }]);
        assert_eq!(edit(&mut m, "한{ㄱ|}"), vec![Call::Mark { range: None, text: "ㄱ".into(), selected: 1..1 }]);
    }

    #[test]
    fn a_marked_edit_beside_a_plain_one_never_auto_pairs() {
        // Text appears before a fresh composition in one step: replaced by range, not typed.
        let mut m = mirror(0, "a|");
        assert_eq!(
            edit(&mut m, "a({x|}"),
            vec![rep(1..1, "(", ""), Call::Mark { range: Some(2..2), text: "x".into(), selected: 1..1 }]
        );
    }

    #[test]
    fn the_window_stays_while_the_caret_has_room() {
        let text: String = "x".repeat(2000);
        let mut m = Mirror::default();
        let editable = 0..2000;
        let w = m.preferred_window(&(1000..1000), Some(&editable));
        assert_eq!(w, 1000 - CONTEXT..1000 + CONTEXT);
        let units = u(&text[w.clone()]);
        let SyncPlan::Rewrite { start, text: t, selection } = m.plan(w.start, &units, &(1000..1000), None) else { panic!() };
        assert_eq!(selection, CONTEXT..CONTEXT);
        m.adopt(start, t, selection);
        // A caret move within the window only selects.
        assert_eq!(m.preferred_window(&(1100..1100), Some(&editable)), w);
        assert_eq!(m.plan(w.start, &units, &(1100..1100), None), SyncPlan::Select(CONTEXT + 100..CONTEXT + 100));
        // Too near the edge: a new window.
        let near = w.end - 10;
        assert_ne!(m.preferred_window(&(near..near), Some(&editable)), w);
    }

    #[test]
    fn the_window_never_leaves_the_editable_range() {
        let m = Mirror::default();
        assert_eq!(m.preferred_window(&(12..12), Some(&(10..30))), 10..30);
        // A short block's window is the block, and stays while the caret moves to its very ends.
        let m = Mirror { start: 10, text: u(&"y".repeat(20)), selection: 2..2, marked: None };
        assert_eq!(m.preferred_window(&(10..10), Some(&(10..30))), 10..30);
        assert_eq!(m.preferred_window(&(30..30), Some(&(10..30))), 10..30);
        // The caret went to another block: that block.
        assert_eq!(m.preferred_window(&(45..45), Some(&(40..50))), 40..50);
    }

    #[test]
    fn plan_writes_only_what_changed() {
        let m = mirror(10, "ab|");
        assert_eq!(m.plan(10, &u("ab"), &(12..12), None), SyncPlan::Keep);
        assert_eq!(m.plan(10, &u("ab"), &(10..11), None), SyncPlan::Select(0..1));
        // The app auto-paired what the keyboard typed: the view learns the closing bracket.
        assert_eq!(m.plan(10, &u("a()"), &(12..12), None), SyncPlan::Rewrite { start: 10, text: u("a()"), selection: 2..2 });
    }

    #[test]
    fn a_composition_the_app_still_holds_is_left_alone_and_one_it_lost_is_rebased() {
        let mut composing = mirror(10, "ab|");
        edit(&mut composing, "ab{か|}");
        // The window stays put while composing, wherever the selection is.
        assert_eq!(composing.preferred_window(&(10..10), Some(&(10..10_000))), 10..13);
        let rebase = |text: &str, sel: Range<usize>| SyncPlan::Rebase { start: 10, text: u(text), selection: sel.start - 10..sel.end - 10 };
        // In step: same text, same marked range in the app.
        assert_eq!(composing.plan(10, &u("abか"), &(13..13), Some(&(12..13))), SyncPlan::Keep);
        // The app ended the composition (a click, a command, a newline it committed): rebase.
        assert_eq!(composing.plan(10, &u("abか"), &(13..13), None), rebase("abか", 13..13));
        // An edit from elsewhere moved it: the app's marked range is no longer where the keyboard's is.
        assert_eq!(composing.plan(10, &u("xabか"), &(14..14), Some(&(13..14))), rebase("xabか", 14..14));
        // Same place, but the text under the window changed.
        assert_eq!(composing.plan(10, &u("aXか"), &(13..13), Some(&(12..13))), rebase("aXか", 13..13));
        // After a rebase the mirror holds the app's text and no composition: the next step is plain typing.
        let SyncPlan::Rebase { start, text, selection } = composing.plan(10, &u("abか"), &(13..13), None) else { panic!() };
        composing.adopt(start, text, selection);
        assert_eq!(composing.marked, None);
        assert_eq!(edit(&mut composing, "abかx|"), vec![ty("x")]);
    }

    #[test]
    fn after_an_app_rewrite_the_next_edit_diffs_against_it() {
        // Typing "(" was auto-paired by the app; the sync wrote "()" with the caret inside.
        let mut m = mirror(0, "|");
        assert_eq!(edit(&mut m, "(|"), vec![ty("(")]);
        let SyncPlan::Rewrite { start, text, selection } = m.plan(0, &u("()"), &(1..1), None) else { panic!() };
        m.adopt(start, text, selection);
        assert_eq!(edit(&mut m, "(x|)"), vec![ty("x")]);
    }

    #[test]
    fn diff_widening_keeps_both_texts_aligned() {
        let old = u("abcdef");
        let new = u("abXdef");
        let mut d = Diff::between(&old, &new);
        assert_eq!(d, Diff { start: 2, old_end: 3, new_end: 3 });
        d.cover_old(&(1..5));
        assert_eq!(d, Diff { start: 1, old_end: 5, new_end: 5 });
        assert_eq!(&old[d.old_end..], &new[d.new_end..]);
        assert_eq!(&old[..d.start], &new[..d.start]);
    }
}

#[cfg(test)]
mod property {
    //! Whatever UIKit does to the view, the calls rebuild exactly its text and marked range in the app.
    //! Std-only (no proptest here), so a fixed-seed xorshift drives 20 000 random edits.

    use super::*;

    /// The app as the handler contract describes it: a document, a selection, a marked range.
    struct App {
        doc: Vec<u16>,
        selection: Range<usize>,
        marked: Option<Range<usize>>,
    }

    impl App {
        fn replace(&mut self, range: Range<usize>, text: &str) -> Range<usize> {
            let units: Vec<u16> = text.encode_utf16().collect();
            let (start, end) = (range.start, range.start + units.len());
            self.doc.splice(range, units);
            self.selection = end..end;
            start..end
        }

        fn fallback(&self) -> Range<usize> {
            self.marked.clone().unwrap_or(self.selection.clone())
        }

        fn apply(&mut self, call: Call) {
            match call {
                Call::Type(text) => {
                    let r = self.selection.clone();
                    self.replace(r, &text);
                }
                Call::Return => {
                    let r = self.selection.clone();
                    self.replace(r, "\n");
                }
                Call::Replace { range, text, .. } => {
                    self.replace(range, &text);
                }
                Call::Commit { range, text } => {
                    let r = range.unwrap_or_else(|| self.fallback());
                    self.replace(r, &text);
                    self.marked = None;
                }
                Call::Mark { range, text, .. } => {
                    let r = range.unwrap_or_else(|| self.fallback());
                    self.marked = Some(self.replace(r, &text));
                }
                Call::Cancel | Call::Backspace | Call::Select(_) => unreachable!("not generated"),
            }
        }
    }

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }

        fn text(&mut self, max: usize) -> Vec<u16> {
            let pieces = ["a", "b", " ", "😀", "か", "\n"];
            let n = self.below(max + 1);
            (0..n).flat_map(|_| pieces[self.below(pieces.len())].encode_utf16().collect::<Vec<_>>()).collect()
        }

        /// A UTF-16 offset in `text` that doesn't split a surrogate pair.
        fn boundary(&mut self, text: &[u16]) -> usize {
            let mut at = self.below(text.len() + 1);
            if at < text.len() && is_low_surrogate(text[at]) {
                at -= 1;
            }
            at
        }

        fn range(&mut self, text: &[u16]) -> Range<usize> {
            let (a, b) = (self.boundary(text), self.boundary(text));
            a.min(b)..a.max(b)
        }
    }

    #[test]
    fn calls_rebuild_the_native_text_and_marked_range() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        for _ in 0..2_000 {
            let start = rng.below(50);
            let mut prefix = vec![u16::from(b'p'); start];
            let initial = rng.text(8);
            let selection = rng.range(&initial);
            let mut mirror = Mirror { start, text: initial.clone(), selection: selection.clone(), marked: None };
            prefix.extend_from_slice(&initial);
            let mut app = App { doc: prefix, selection: shift(&selection, start), marked: None };
            for _ in 0..10 {
                // UIKit replaces some range of the view with some text, and maybe leaves part of the
                // result marked. An empty marked result is a cancel, which restores rather than rebuilds.
                let old = mirror.text.clone();
                let r = rng.range(&old);
                let ins = rng.text(3);
                let mut new = old[..r.start].to_vec();
                new.extend_from_slice(&ins);
                new.extend_from_slice(&old[r.end..]);
                let marked = (rng.below(3) == 0).then(|| rng.range(&new)).filter(|m| !m.is_empty());
                if mirror.marked.is_some() && marked.is_none() && new == old {
                    continue;
                }
                let selection = rng.range(&new);
                let calls = mirror.import(Native { text: &new, selection: selection.clone(), marked: marked.clone() }, Cause::Edit);
                let cancel = calls.contains(&Call::Cancel);
                if cancel {
                    // Withdrawn: the app restores what it had; the sync rewrites the view from it.
                    break;
                }
                for call in calls.into_iter().filter(|c| !matches!(c, Call::Select(_))) {
                    app.apply(call);
                }
                assert_eq!(app.doc[start..], new[..], "the app's text after {:?}", String::from_utf16_lossy(&new));
                assert_eq!(app.doc[..start], vec![u16::from(b'p'); start][..], "nothing before the window changes");
                assert_eq!(app.marked, marked.as_ref().map(|m| shift(m, start)));
                // The sync puts the app's selection where the keyboard left it (a `Select` call or the
                // next write), so the next edit's fallback range is the view's.
                app.selection = shift(&selection, start);
            }
        }
    }
}
