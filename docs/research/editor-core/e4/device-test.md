# E4 — iPhone device test

What Sahil does on the phone to pass E4's iPhone gate (`PLAN-editor.md` E4: "on the iPhone, long-press selection,
handles, autocorrect and dictation pass on a device"), and what each step should show. Written 2026-10-24 with the
build that added `pile-editor/src/touch.rs` and the gpui-mobile mirror patch (`vendor/README.md`,
`vendor/gpui-mobile/src/ime_mirror.rs`). Everything here that a headless test can check is already checked (§4);
this list is what only a phone can show.

## 0. Setup

1. Phone paired, unlocked, Developer Mode on. In Settings → General → Keyboard: Auto-Correction **on**, Predictive
   **on**, Smart Punctuation either way (the editor turns smart quotes and dashes off itself), Enable Dictation **on**.
   Keyboards installed: English (US), Japanese – Romaji, Chinese Simplified – Pinyin QWERTY, Korean.
2. `scripts/ios.sh device --editor` (release build). The app opens the editor's test page, not pile: the new editor
   over this document (`crates/pile-ios/src/editor_demo.rs`), never saved, so every launch starts from it:

   ```
   # Touch and keyboard

   quick select value

   A paragraph long enough to wrap across three or four lines on a phone, so that a handle can be dragged from one
   line into the next and back again without lifting the finger.

   - one
   - two

   Type here: 

   Code `teh` stays as typed.
   ```

3. The grey line at the bottom is the status: `sel A..H  marked M  len N` — the selection's anchor and head (UTF-8
   bytes), the marked (composing) range or `none`, and the document's length. At launch: `sel 0..0  marked none
   len 270`. Byte offsets used below: `quick` 22–27, `select` 28–34, `value` 35–40, the end of `Type here: ` 241,
   `teh` 249–252.
4. Relaunch (`scripts/ios.sh device --editor` again, or kill and reopen with the same command) between sections
   when a step says "fresh".

Record for each step: pass, or what happened instead (a screenshot and the status line).

## 1. Long-press selection

1. **Long press on `select`** (hold still ~0.5 s). Expected: `select` highlighted, `sel 28..34`; no menu while the
   finger is down; the text doesn't shift (the markers of the heading above don't reveal).
2. **Without lifting, slide right onto `value`.** Expected: the selection grows a word at a time: `sel 28..40`.
   Slide back left onto `quick`: `sel 34..22` (the press's word stays selected; anchor at its far end).
3. **Lift.** Expected: a dark menu appears above the selection with **Cut · Copy · Paste · Select All**; a handle at
   each end: a bar the line's height with a round knob above the start and below the end, in the caret's colour.
4. **Long press on the blank between `two` and `Type`** (the empty line). Expected: a caret there, no handles, the
   menu shows **Paste · Select All** only.
5. **Haptics/feel** (no expected value; note it): does the press take as long as in Notes? Is there any lag between
   lift and the menu?

## 2. Handles

Fresh. Long press `select`, lift (menu and handles showing).

1. **Drag the end knob** (below the line, right of `select`) to the end of `value`. Expected: the menu hides during the
   drag; `sel 28..40`; the finger is never over the text it moves (the handle follows with the offset you grabbed it
   at); lift → the menu comes back.
2. **Drag the start knob** (above the line) left to before `quick`. Expected: `sel 40..22`; the end stays at 40.
3. **A handle never collapses the selection:** long press `select`, lift, and drag its end knob left onto the start
   of `select` and beyond. Expected: it stops one character short of the start (`sel 28..29` at the least); it never
   shows an empty range.
4. **Swapping ends:** long press `quick`, lift, drag its **start** knob right, past the end of `quick`, into
   `select`. Expected: the ends swap: `sel 27..31` or so (anchor 27, the old end; head where the finger is), and the
   finger now holds what is drawn as the end handle; drag back left past 27 and it is the start again.
5. **Across lines:** long press `paragraph`, lift, drag the end knob down through the wrapped paragraph onto `two`.
   Expected: the selection follows line by line, the view scrolls if you reach the bottom edge (keyboard hidden, or
   drag towards it), and back up again.
6. **Handles go away when anything else moves the selection:** with handles showing, tap elsewhere. Expected: caret
   at the tap, no handles, no menu. Again with handles showing, type a letter (keyboard up): the selection is
   replaced and the handles go.

## 3. Edit menu

Fresh.

1. Long press `select`, lift, **Copy**. Expected: the menu closes, the handles stay, `sel 28..34`.
2. Long press in the empty space right of `Type here: ` (past the line's end), lift: a caret at 241 with **Paste ·
   Select All**. **Paste.** Expected: `select` inserted, `len 276`, `sel 247..247`.
3. **A tap on the selection reopens its menu:** long press `quick`, lift, **Copy** (the menu closes, the handles
   stay), then tap on `quick`. Expected: the menu reopens, `sel 22..27` unchanged.
4. **Select All**: everything selected (`sel 0..N`, N the status's `len`), a handle at each end of the document
   that's in view, the menu stays open.
5. **Cut** (after step 4, or on a word). Expected: the text goes, `len` drops by the selection's length, no handles.
   Paste it back in Notes to confirm the clipboard holds exactly the text (this also checks the clipboard patch: no
   stray bytes after the copied text).
6. **Double tap** on `value`. Expected: `value` selected with handles and the menu, as a long press would.

## 4. Keyboard, autocorrect, predictive, dictation

Fresh. Tap at the end of `Type here: ` (the keyboard comes up; `sel 241..241`).

1. **Typing:** type `hello`. Expected: `len 275`; the predictive bar shows suggestions for `hello`, not blank
   suggestions for a new word (it sees the line: that's the mirror).
2. **Autocorrect:** type ` teh` then space. Expected: `teh` becomes `the` as you press space (the autocorrect bubble,
   if it shows, sits at the word, not at the screen's top-left corner); the line reads `Type here: hello the ` with the
   caret after the final space: `sel 251..251  len 280`. (No ⌘Z on the phone keyboard; undo is tested on the Mac.)
3. **Revert an autocorrection:** tap Backspace right after the space. iOS offers the original `teh` in the bar (or
   reverts it). Expected: whichever iOS does, the page shows the same text as the keyboard thinks it has (type
   another letter and check it lands at the caret).
4. **Predictive pick that replaces a word:** type `wor` and tap a suggestion in the bar (e.g. `world`). Expected:
   `wor` is replaced by `world ` (with the space iOS adds), not `worworld`.
5. **Autocorrect off in code:** tap just before the closing backtick of `` `teh` `` on the last line (after `teh`,
   byte 252), type a space, `teh` and a space. Expected: nothing inside the code span is corrected (the editor tells
   the keyboard to stop correcting there); move the caret after `stays` and type ` teh ` : corrected again.
6. **Markdown characters type as themselves:** on a new line type `"quoted"` and `---`. Expected: straight quotes and
   three hyphens (no curly quotes, no em dash).
7. **Return in a list:** tap at the end of `- two`, press Return. Expected: a new `- ` item, caret after it; Return on
   the empty item ends the list.
8. **Held Backspace:** at the end of `Type here: hello…`, hold Backspace. Expected: it keeps deleting, through the
   start of that line into the previous one (it doesn't stop at the line's start), accelerating to words as usual.
9. **Backspace at a list item's start:** caret right after `- ` of `- two`, Backspace. Expected: what the Mac does at
   the same place (the item's marker goes, not just the space).
10. **Space-bar trackpad:** long press the space bar and slide. Expected: the caret moves in the page as you slide
   (the status `sel` follows), and typing lands at the new place.
11. **Dictation:** tap the microphone, say "hello world, this is a test", stop. Expected: the words land at the caret,
   the marked/placeholder state ends (`marked none`), the caret after the text. Then select a word by long press and
   dictate over it: the selection is replaced.
12. **Dictation editing (if offered by iOS):** say "replace test with check". Expected: the word in the page changes
   (a range replacement); if iOS only inserts the phrase, note it.

## 5. Input methods

Fresh. Tap at the end of `Type here: ` each time.

1. **Japanese – Romaji:** type `nihon`. Expected: `にほん` appears underlined in the page (marked: `marked 241..250`),
   at the caret, the heading above doesn't reveal or shift. Tap a candidate `日本` in the bar → `marked none`,
   `len 276`. Type `nihongo`, convert with the space bar twice (candidates change in place), then tap Return/確定:
   committed once, not twice.
2. **Chinese – Pinyin:** type `zhongguo`, pick `中国`. Expected: committed once at the caret; then type `zhong`, pick
   only the first candidate `中`, keep typing `guo`, pick `国` → `中国`, no doubled syllables, no leftover Latin.
3. **Korean:** type 한국어 (ㅎㅏㄴㄱㅜㄱㅇㅓ). Expected: each syllable composes in place and commits as the next
   starts; the final text is `한국어`, nothing doubled. Backspace mid-syllable decomposes it (한 → 하).
4. **Tap away mid-composition:** type `nihon` (marked) and tap elsewhere in the page. Expected: `にほん` stays as
   typed (committed), `marked none`, the caret moves to the tap; nothing lands later at the old place.
5. **Candidate placement:** during 1–3, is any floating UI (iOS shows little on iPhone; the autocorrect bubble,
   dictation's waveform, the marked-text candidates in landscape) at the caret rather than the top-left corner?

## 6. Hardware keyboard (optional, if one is paired)

1. Type, arrows, ⌘C/⌘V, Return in a list: as on the Mac.
2. Switch to Japanese with the globe key, type `nihon` + Space + Return: one commit.

## What is checked without a phone, and what isn't

Headless (`cargo test -p pile-editor touch`, and the mirror's
`rustc --edition 2024 --test vendor/gpui-mobile/src/ime_mirror.rs -o /tmp/ime_mirror && /tmp/ime_mirror`):

- long press → word, sweep by words, release → menu; whitespace → caret with a menu and no handles;
- handles drawn at the ends (two bars, two knobs), gone when anything else moves the selection;
- handle drags move one end, swap past the other, never collapse; the menu hides during a drag and comes back;
- a tap inside the selection reopens the menu, elsewhere ends it; a double tap is a touch selection, a double click
  isn't; Copy / Select All / Cut;
- the mirror's import: typing at the caret stays typing (auto-pair applies), Return is the Enter key, Backspace is
  the Backspace key (also at the block's start), autocorrect / predictive / dictation name their document range,
  surrogate pairs aren't split, Japanese / Pinyin partial commit / Korean commit-and-mark sequences, cancel; the sync
  plan (window kept while the caret has room, never past the editable range, no writes while composing, a rewrite
  when the app did more than the keyboard); a 20 000-edit randomized check that the calls rebuild exactly the
  view's text and marked range in the app.

On the simulator (`scripts/ios.sh test`, `EditorDemoUITests` in `crates/pile-ios/ios/UITests`), through UIKit's
real keyboard and gpui-mobile's recognizer: a tap brings up the keyboard and typing reaches the page through the
mirror with the caret after it; Return after `- two` continues the list; a long press on `select` selects it; the
end handle dragged to `value` extends the selection. pile's own UI tests (the old editor on the same patched
gpui-mobile) still pass. Typed by XCUITest (`typeText("I think teh ")`), `teh` stayed uncorrected and no replacement
reached the mirror (2026-10-24), so autocorrect is the phone's to show.

Only the phone shows:

- whether UIKit actually sends autocorrect, predictive picks and dictation results through `replaceRange:withText:`
  / `insertText:` / the delegate's `textViewDidChange:` (all three are imported; which one iOS uses per feature is
  [INFERENCE]);
- whether writing the mirror (`setText:`, `setSelectedRange:`) resets the keyboard's state in a way that loses a
  suggestion (the sync writes only when the view and the page differ, and never while composing);
- where iOS draws its floating UI from `caretRectForPosition:` / `firstRectForRange:` and the view's frame (moved to
  the caret on each frame);
- that a trait change (autocorrect off in code) takes effect immediately (`reloadInputViews`);
- dictation's placeholder (UIKit inserts and removes it inside the view itself; [INFERENCE] it reaches the page only
  as the final text);
- long-press timing, haptics, and how the handles feel to drag;
- the clipboard round trip (the patched `write_to_clipboard`).
