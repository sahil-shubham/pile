# E4 — Input and IME: implementation recipe

Scope: PLAN-editor D13, D14 and D18, and E4 items 1–4. Everything here was read on 2026-10-24. Claims not read
in source are marked [INFERENCE].

Path roots:
- `R` = `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f`
- `G` = `R/gpui-pre-0.3.9/src`
- `M` = `R/gpui-pre-macos-0.3.9/src` (the macOS platform crate actually linked: `Cargo.lock:3005-3008`)
- `ED` = `crates/pile-editor/src`
- `GM` = `vendor/gpui-mobile/src`
- `GB` = `vendor/gpui-base/src`
- `ZED` = `~/ref/zed` at `f16f965`

## 1. GPUI's input-handler contract (gpui-pre 0.3.9, macOS)

### 1.1 Trait and handler installation
- `EntityInputHandler` is at `G/input.rs:13-125`. The required methods are `text_for_range`, `selected_text_range`,
  `marked_text_range`, `unmark_text`, `replace_text_in_range`, `replace_and_mark_text_in_range`,
  `bounds_for_range` and `character_index_for_point`. These have defaults:
  - `paste` → `replace_text_in_range(None, text)` (`:42-46`)
  - `set_selected_text_range`: a no-op (`:85-91`)
  - `text_length_utf16` → `None` (`:94-100`)
  - `accepts_text_input` → `true` (`:103`)
  - `text_input_configuration` (`:108-113`)
  - `text_input_editable_range` → `None` (`:117-123`). **This is the name in 0.3.9.**
- `ElementInputHandler` adds `element_bounds` (`:248`). Its `prefers_ime_for_printable_keys` delegates to
  `accepts_text_input` (`:262-265`). `PlatformInputHandler::query_prefers_ime_for_printable_keys` answers false while
  a multi-stroke binding is pending (`G/platform.rs:2203-2211`).
- **Every range is in UTF-16 code units of the whole document.** The trait docs are at `G/platform.rs:2300-2400`
  (`bounds_for_range` is the `firstRect` doc, `set_selected_text_range` is the reverse flow on iOS and Android, and
  `text_input_editable_range` is at `:2380-2395`). `UTF16Selection { range, reversed }` is at
  `G/platform.rs:2227-2234`.
- Installation: `window.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx)` runs in paint. It
  installs only if `focus` is focused (`G/window.rs:5391-5405`) and lasts until the next frame. pile does this at
  `ED/element.rs:214`.
- `Window::invalidate_character_coordinates()` (`G/window.rs:6653-6662`) works on the next frame:
  1. It takes the handler.
  2. It calls `selected_bounds`, which runs `compute_ime_candidate_bounds` (`G/platform.rs:2094-2135`). With marked
     text, that walks back from the caret over the marked range, calling `bounds_for_range(i..i)` for each UTF-16
     index to find the visual line start, so expect O(marked len) calls per invalidate.
  3. It calls `platform_window.update_ime_position(bounds)`.
- On macOS, `update_ime_position` ignores `bounds`. It spawns a foreground task that sends
  `[[NSTextInputContext currentInputContext] invalidateCharacterCoordinates]` (`M/window.rs:2137-2151`).

### 1.2 NSTextInputClient → handler mapping (`M/window.rs`)
The selectors are registered at `:238-299`.

| AppKit selector | Implementation | Handler call |
|---|---|---|
| `validAttributesForMarkedText` | `:3366-3368` | none; returns an empty `NSArray`, so AppKit sends no underline or clause attributes; the clause shape lives only in `selectedRange` |
| `hasMarkedText` | `:3370-3375` | `marked_text_range().is_some()` |
| `markedRange` | `:3377-3382` | `marked_text_range()`, or `NSRange::invalid()` |
| `selectedRange` | `:3384-3391` | `selected_text_range(false)`; `reversed` is dropped |
| `firstRectForCharacterRange:actualRange:` | `:3393-3421` | `bounds_for_range(range)`; flips y into screen space through `get_frame` (`:3423-3435`); **`actualRange` is never written** |
| `insertText:replacementRange:` | `:3437-3453` | `replace_text_in_range(replacement_range.to_range(), text)`; attributed strings are flattened to `string` |
| `setMarkedText:selectedRange:replacementRange:` | `:3455-3477` | `replace_and_mark_text_in_range(replacement, text, selected)`; `selected` is relative to `text` and in UTF-16 |
| `unmarkText` | `:3478-3480` | `unmark_text()` |
| `attributedSubstringForProposedRange:actualRange:` | `:3482-3510` | `text_for_range(range, &mut adjusted)`; returns nil for an empty range; writes `actualRange` only when `adjusted != range` |
| `doCommandBySelector:` | `:3512-3531` | ignores the selector and re-dispatches the pending `keystroke_for_do_command` as a `KeyDown` to the keymap |
| `characterIndexForPoint:` | `:3592-3600` | `character_index_for_point(point)`, or `NSNotFound` |

`replacementRange` is `NSNotFound` → `None` via `to_range()`. With `None`, the handler uses the marked range if
there is one, else the selection.

### 1.3 When the calls arrive
- **Key down** (`M/window.rs:2648-2786`). The key goes to `inputContext.handleEvent` first (`:2706-2741`) when:
  - marked text exists (`is_composing`, `:2683-2686`);
  - or an IME source is active, the key is printable without ctrl, fn or cmd, and the handler prefers the IME
    (`:2701-2713`);
  - or the key has no `key_char` and no ctrl, fn or cmd (arrows, Esc, Return, `:2715-2720`).

  If the IME doesn't use the key, it calls `doCommandBySelector:`, and that runs the keymap (`:3512-3531`, then
  `:2738-2741`). Otherwise bindings run first (`:2746`). The input context sees the key only if nothing handled it
  (`:2770-2778`).

  Consequences:
  - With marked text, **Return, Esc and arrows reach the IME first**. Kotoeri and Pinyin consume Return as commit
    (`insertText:`) [INFERENCE].
  - A dead-key layout commits the accent with `insertText:` and then calls `doCommandBySelector:(insertNewline:)`.
    That reaches pile's Enter binding *after* the commit [INFERENCE].
- **Held keys**: when `apple_press_and_hold_enabled()` is false, a held key is inserted directly
  (`:2754-2768`).
- **Mouse down**: the event is first sent to `inputContext.handleEvent` (`:2882-2890`) and only then dispatched to
  GPUI. An IME with a candidate window commits or cancels on that click [INFERENCE]. A pending dead key survives it
  (Zed #62058; §4).
- **Geometry queries** (`firstRect…`, `characterIndexForPoint:`, `attributedSubstring…`) arrive synchronously
  during `handleEvent`, and again after `invalidateCharacterCoordinates` [INFERENCE: AppKit re-queries lazily].
  They run with the handler borrowed out of the window state (`with_input_handler`, `M/window.rs:3776-3790`).
- **`text_input_editable_range` is ignored on macOS and iOS.** No reference exists in `M` or `GM` (grep). Its only
  consumer is gpui-pre-web's textarea mirror (`R/gpui-pre-web-0.3.8/src/ime_mirror.rs:370-405`). Implementing it is
  correct and cheap but changes nothing on macOS today. It is the contract a mirrored iOS input would need (§5.3).

## 2. pile-editor's handler today vs D13

### 2.1 What exists
The handler is `impl EntityInputHandler for MarkdownEditor` at `ED/editor.rs:1372-1457`. Composition state is
`Composition { marked, original, selection }` (`:104-115`); the field is at `:204`.

- **`text_for_range`** (`:1373-1377`): UTF-16 → bytes via `Text::utf16_to_byte`. That is the rope's metric
  (`crates/pile-markdown/src/text.rs:173-184`), which [INFERENCE: crop rope with its UTF-16 metric] is O(log n). It
  always writes `adjusted` (harmless, since AppKit compares, `M:3496-3500`).
- **`selected_text_range`** (`:1379-1382`): returns the main range only. It ignores `ignore_disabled_input` and
  read-only mode.
- **`marked_text_range`** (`:1384-1386`) returns the composition's `marked` range.
- **`replace_and_mark_text_in_range`** (`:1422-1444`):
  - Empty text cancels via `revert_composition` (`:1206-1217`): no undo step, and the selection is restored.
  - Otherwise `compose` (`:1181-1203`) runs. It replaces `range`, falling back to `marked` and then the main
    selection, with `HistoryPolicy::Skip` and `Input::Compose`.
  - It stores `original` and the pre-composition selection.
  - The IME's selection inside the text is mapped correctly, relative to the *new* text (not #64389's bug;
    test at `ED/tests.rs:771-777`).
  - It recomputes reveal under `Freeze::Composing` (`:533-534`).
- **`replace_text_in_range`** (`:1396-1420`):
  - With a composition, it calls `commit_composition` (`:1219-1231`). That reverts to the original (Skip), then
    replaces with `Isolate::Before` + `Input::Type`, so the whole composition is **one undo step, never joined to
    earlier typing** (test at `ED/tests.rs:743-756`). This matches D13's "one group" in effect, though the
    mechanism differs from Zed's `group_until_transaction`.
  - Without a composition and `Some(range)`, it does a plain replace and puts the caret at the end of the
    replacement.
  - With `None`, it calls `type_text` (`:1167-1175`), which runs auto-pair, table cell typing, or plain replace.
- **`unmark_text`** (`:1389-1394`) commits the marked text as it stands.
- **`bounds_for_range`** (`:1446-1451`) calls `ensure_pos` on both ends, then `MarkdownEditor::bounds_for_range`
  (`:373-382`). That is the real union of `rects_for_range` (`:411-431`), which is wrap- and conceal-aware, gives a
  caret-wide rect for an empty range, and returns `None` when the range isn't laid out.
- **`character_index_for_point`** (`:1453-1456`) calls `hit` (`:903-911`), then `pos_at` (`:1326`), then
  `LineLayout::hit` (`ED/layout.rs:174-193`). That maps display → source with `bias_for(assoc)` (`layout.rs:65-69`),
  so the bias is Left or Right by side, not always `Bias::Left`.
- **External edits during a composition** (`:560-585`): an edit inside the marked text ends the composition, and an
  edit outside it remaps `marked`, `original` and the saved selection. Tests are at `ED/tests.rs:883-901`.
- **Invalidation**: `window.invalidate_character_coordinates()` runs on **every focused paint**
  (`ED/element.rs:215-217`).
- **Read-only** blocks both writers (`:1398`, `:1430`; test at `ED/tests.rs:722-733`).

### 2.2 Gaps against D13 and E4

| # | D13/E4 requirement | Today | Fix (where) |
|---|---|---|---|
| G1 | IME sees only the active block (`text_input_editable_range`) | not implemented (trait default `None`, `G/input.rs:117-123`) | Add `text_input_editable_range` in the impl (`ED/editor.rs:1372`): `syntax().block_at(main.head())` → `to_utf16(start..start+len)`. No effect on macOS or iOS today (§1.3); needed for web and for a mirrored iOS input |
| G2 | Composition drawn with an underline decoration | nothing paints `marked` (grep: `composition`/`marked` appear only in `editor.rs` and tests) | Add the marked range as a 1 px underline run in layout. The runs come from `conceal::flatten(&display.marks, …)` (`ED/layout.rs:788`); add a mark kind, or overlay a quad from `rects_for_range(marked)` bottoms in `element.rs` paint. Zed uses a text highlight, `ZED/crates/editor/src/input.rs:3025-3037`. The clause (IME `selected`) is drawn as a thicker underline [INFERENCE: AppKit convention] |
| G3 | No auto-pair, input rules or list continuation while marked | composition and commit use plain `Edit::replace` (`:1194`, `:1224`), so no auto-pair ✓. But **bound commands still run with a live composition**: `run_bound` (`:1036-1042`) and `run_edit` (`:1090-1143`) never look at `self.composition` | At the top of `run_bound`: `if self.composition.is_some() { self.end_composition(Commit) }`, then run the command (D13 "Enter commits first"; it covers Enter → list continuation, Tab, Backspace, structure commands) |
| G4 | Reveal frozen | ✓ `compute_reveal` `Freeze::Composing` (`:533-534`), recomputed in `compose` (`:1202`) | — |
| G5 | Never spans a block split | not enforced. (a) Marked `text` containing `\n` is accepted. (b) A composition started over a selection spanning blocks marks a range across blocks | In `replace_and_mark_text_in_range`: if `text` contains `\n`, route to `replace_text_in_range` (commit). If the start range crosses blocks (`block_at(r.start) != block_at(r.end)`), first dispatch `replace_selection("")` as its own `Input::Type` step, then compose at the caret (CM6 refuses multi-line compositions, `docview.ts:610-611`) |
| G6 | Mouse-down ends the composition | `mouse_down` (`:932-962`) and `select_pointer` (`:921-930`) don't. `apply` only touches `composition` on doc changes (`:557-585`), so a click leaves `marked` set at the old place | First line of `mouse_down`: `self.end_composition(Commit)`. The Mac IME has already seen the click (`M:2882-2890`); committing "as stands" matches NSTextView [INFERENCE]. Then the platform discards (§4) |
| G7 | Focus loss ends the composition | `on_blur` (`:238-243`) doesn't | `on_blur`: `end_composition(Commit)` |
| G8 | Undo ends the composition | `EditCommand::Undo` (`:1113-1119`) runs `pile_markdown::undo` with the marked text still in the doc and `composition` set | Covered by G3 (commit, then undo takes the commit back, so the net effect is that the composition vanishes). Alternative: cancel via `revert_composition` and consume the ⌘Z. **Choose one; this recipe uses commit-then-undo** because it is uniform with G3 |
| G9 | Any non-IME selection change ends the composition | keyboard and Vim selections (`set_selection` `:478`, `run` `:447`) keep it | `apply` (`:545`): when `tr.selection_set()` and the user event isn't `Input::Compose`, end the composition. Mac arrows during composition go to the IME first (§1.3), so this only fires for programmatic or host moves |
| G10 | `character_index_for_point` through the conceal map with `Bias::Left` | uses `bias_for(assoc)` (`ED/layout.rs:192`) | Add `LineLayout::hit_index(x,y)` returning `display.to_source(d, Bias::Left)`, as Zed does (`ZED/…/input.rs:3132-3135`: `previous_valid` + `Bias::Left`). Return `None` outside the text hitbox, not `pos_at`'s clamped end |
| G11 | `invalidate_character_coordinates` after every selection or layout change | called every focused paint (`ED/element.rs:215-217`): a superset, costing one ObjC message per frame (`M:2137-2151`) | Keep it; it is also what drives the §4 patch. Optionally gate it on `version` or selection changes |
| G12 | Replacements elsewhere (autocorrect, dictation, emoji over a range) keep the caret | `replace_text_in_range(Some(r))` with no composition always sets `Selection::cursor(r.start+len)` (`:1406-1410`), so autocorrecting `teh` after `teh␣` moves the caret before the space | Map the selection through the change (`Assoc::After` for heads after `r.end`). Use the cursor-at-end only when the selection lies within `r` |
| G13 | Commits isolated per composition | `Isolate::Before` on every commit (`:1228`): Korean commits once per syllable (§6.3), so a 20-syllable sentence takes 20 ⌘Z presses | Commits that directly follow a commit at the same caret should coalesce like typing. Keep `Isolate::Before` only when the previous step wasn't an IME commit adjacent to it. **Decision for E4** |
| G14 | Multi-caret | `compose` collapses to one caret (`:1187-1190`); Zed composes into every selection (`ZED/…/input.rs:2948-3070`) | pile: drop the secondary carets when a composition starts (documented). Simpler, and avoids Zed's relative-range quirks (`:2873-2894`) |
| G15 | Read-only has no IME | `selected_text_range` still answers; `accepts_text_input` is default `true` | Override `accepts_text_input` → `!read_only`; return `None` from `selected_text_range` when read-only && `!ignore_disabled_input` (Zed `input.rs:2821-2842`) |
| G16 | AppKit told to discard marked text | no platform API | §4 vendor patch; G6–G9 then suffice |
| G17 | `set_document` mid-composition | clears `composition` (`:469`) | fine with §4 (AppKit is told on the next frame) |

Shape the recipe as one private method, `end_composition(how: Commit | Cancel)`, called from G3, G6, G7, G8 and G9.
Commit = `unmark_text`'s body (`:1389-1394`). Cancel = `revert_composition` (`:1206`).

## 3. Zed's composition handling and known bugs

All of `ZED/crates/editor/src/input.rs`, verified at `f16f965` (`impl EntityInputHandler for Editor` at `:2798`):
- `replace_and_mark_text_in_range` (`:2948-3086`):
  - The marked ranges become anchors `start.bias_left`/`end.bias_right` (`:3017`), stored as a `HighlightKey::InputComposition`
    1 px underline (`:3026`).
  - Autoclose is disabled around `handle_input` (`:3041-3046`).
  - `new_selected_range` is mapped relative to each marked start and clipped `Bias::Left` (`:3061`).
  - `ime_transaction` + `group_until_transaction` collapse every step and the commit into one undo step
    (`:3073-3085`; the same at `:1883-1895` for pending input).
- `replace_text_in_range` (`:2858-2946`): multi-cursor relative ranges (`:2873-2894`); also groups into
  `ime_transaction` (`:2939`), then unmarks.
- `unmark_text` (`:2853-2856`) only clears the highlight and `ime_transaction`, so marked text stays as typed.
- `bounds_for_range` (`:3088-3120`) uses only `range.start`, sized `(em_width, line_height)`.
- `character_index_for_point` (`:3122-3138`) is `previous_valid` + `Bias::Left`.
- Invalidation: `ZED/crates/editor/src/selection.rs:1543` calls it after every selection change.

Bugs (from `zed.md` §4.3, fetched 2026-10-10):
- **#59636** (open): a caret-like rect for the whole composition, from `bounds_for_range` above. pile already
  returns the union (G-OK).
- **#62058** (open): a dead-key backtick lands at the old position after a click. There is no `discardMarkedText`
  anywhere in `M` (grep, 0.3.9 too). Fixed by §4 together with G6.
- **#64389** (open): GPUI `examples/input.rs` maps `new_selected_range` against the replaced range's end. pile maps
  it relative to the new text (`ED/editor.rs:1440-1443`) ✓.
- **#64687** (open): crash in `NSTextInputContext` with Google Japanese Input during `setMarkedText`/`selectedRange`.
  Add it to the manual matrix.
- **#13838**, **#52591**: auto-surround and two-character mappings with dead keys. pile is safe while compose and
  commit bypass `type_text` (keep it that way).
- **#46084** (closed): the last marked character persisted (terminal).

## 4. The `discardMarkedText` gap

### 4.1 Facts
- `M` never sends `discardMarkedText` (grep; the only `NSTextInputContext` use is `currentInputContext` →
  `invalidateCharacterCoordinates`, `M/window.rs:2143-2147`).
- The view's own context is reachable as `msg_send![this, inputContext]` (`M/window.rs:2734`, `:2775`, `:2886`).
  `this` is the native view (`MacWindowState::native_view: NonNull<Object>`, `:663`).
- `PlatformWindow` (`G/platform.rs:1350-1382`) has no hook for this. The nearest are `update_ime_position` and
  `text_input_state_changed`.
- An explicit API (`Window::discard_marked_text`) would mean vendoring **two** crates, `gpui-pre` (trait and
  `Window` method) and `gpui-pre-macos`. Vendoring all of gpui-pre for one method is heavy.

### 4.2 Minimal patch (one crate, no new API)
Rule: **AppKit is told to drop its marked text when it marked something and the app no longer reports any.** The
platform tracks "AppKit has marked text" itself:
- set by a non-empty `setMarkedText`;
- cleared by `insertText`, `unmarkText` or an empty `setMarkedText`.

On the deferred `update_ime_position` task, when the flag is set and the handler's `marked_text_range()` is `None`
(or no handler is installed), it sends `[[view inputContext] discardMarkedText]` and clears the flag.

pile needs nothing from the platform: it ends its composition (G6–G9), and its every-frame
`invalidate_character_coordinates` (`ED/element.rs:215-217`) does the rest. Zed gets the fix through
`selection.rs:1543`. Because the flag is checked in a spawned task, the handler has been put back and the `App`
isn't borrowed. Calling `marked_text_range()` from inside `update_ime_position` itself would see no handler
(`G/window.rs:6655-6659`), and doing it in `set_input_handler` would re-enter the `App` borrow [INFERENCE].

Vendor: copy `gpui-pre-macos` 0.3.9 into `vendor/gpui-pre-macos` (commit it pristine first, per `vendor/README.md`).
Then add `gpui-pre-macos = { path = "vendor/gpui-pre-macos" }` under `[patch.crates-io]` (`Cargo.toml:21-24`), and
add a README row. Draft (not applied):

```diff
--- a/vendor/gpui-pre-macos/src/window.rs
+++ b/vendor/gpui-pre-macos/src/window.rs
@@ -692,6 +692,10 @@ struct MacWindowState {
     keystroke_for_do_command: Option<Keystroke>,
     do_command_handled: Option<bool>,
+    // pile patch: AppKit's input context holds marked text (a non-empty setMarkedText since the last
+    // insertText/unmarkText). When the app ends its composition on its own (a click, focus loss, undo) the
+    // context must be told, or a pending dead key lands at the old position (zed #62058).
+    appkit_marked: bool,
     external_files_dragged: bool,
@@ -1133,6 +1137,7 @@
                 keystroke_for_do_command: None,
                 do_command_handled: None,
+                appkit_marked: false,
                 external_files_dragged: false,
@@ -2137,9 +2142,14 @@ impl PlatformWindow for MacWindow {
     fn update_ime_position(&self, _bounds: Bounds<Pixels>) {
-        let executor = self.0.lock().foreground_executor.clone();
+        let (executor, closed) = {
+            let lock = self.0.lock();
+            (lock.foreground_executor.clone(), lock.closed.clone())
+        };
+        let state = Arc::downgrade(&self.0);
         executor
             .spawn(async move {
+                if let Some(state) = state.upgrade() {
+                    if_window_not_closed(closed, || unsafe { discard_marked_text_if_ended(&state) });
+                }
                 unsafe {
                     let input_context: id =
                         msg_send![class!(NSTextInputContext), currentInputContext];
@@ -2437,6 +2447,27 @@
+/// pile patch: tells the input context to drop marked text the app no longer has.
+unsafe fn discard_marked_text_if_ended(state: &Arc<Mutex<MacWindowState>>) {
+    let (view, marked) = {
+        let lock = state.lock();
+        (lock.native_view, lock.appkit_marked)
+    };
+    if !marked {
+        return;
+    }
+    let this = unsafe { view.as_ref() };
+    let app_marked = with_input_handler(this, |h| h.marked_text_range()).flatten();
+    if app_marked.is_none() {
+        state.lock().appkit_marked = false;
+        unsafe {
+            let input_context: id = msg_send![this, inputContext];
+            if !input_context.is_null() {
+                let _: () = msg_send![input_context, discardMarkedText];
+            }
+        }
+    }
+}
+
@@ -3449,6 +3480,7 @@ extern "C" fn insert_text(this: &Object, _: Sel, text: id, replacement_range: NSRange) {
         let replacement_range = replacement_range.to_range();
+        get_window_state(this).lock().appkit_marked = false;
         with_input_handler(this, |input_handler| {
             input_handler.replace_text_in_range(replacement_range, text)
         });
@@ -3473,6 +3505,7 @@ extern "C" fn set_marked_text(
         let text = text.to_str();
+        get_window_state(this).lock().appkit_marked = !text.is_empty();
         with_input_handler(this, |input_handler| {
             input_handler.replace_and_mark_text_in_range(replacement_range, text, selected_range)
         });
@@ -3478,3 +3511,4 @@
 extern "C" fn unmark_text(this: &Object, _: Sel) {
+    unsafe { get_window_state(this) }.lock().appkit_marked = false;
     with_input_handler(this, |input_handler| input_handler.unmark_text());
 }
```

Notes:
- Hunk offsets are approximate; the anchors are `M` lines 693, 1135, 2137, 3450, 3474 and 3479.
- `if_window_not_closed` is at `M:1420-1424`, `get_window_state` at `:2464`, and `with_input_handler` at
  `:3776-3790`.
- If `discardMarkedText` makes AppKit call `unmarkText` back synchronously [INFERENCE: undocumented], pile's
  `unmark_text` is a no-op without a composition, and the flag is already clear.
- Optional second call site: after the GPUI dispatch of `MouseDown` in `handle_view_event` (`M:2882-2890`). This
  covers clicks that move focus to a non-text element, where no handler means no `update_ime_position`. pile doesn't
  need it, because the next focused frame discards before the next key [INFERENCE].
- Upstream PR to zed-industries/zed (`crates/gpui_macos`) referencing #62058. Offer the explicit
  `Window::discard_marked_text` variant as the alternative in the PR text.

### 4.3 When pile triggers it
Never directly. Each of these makes `marked_text_range()` `None`:
- mouse-down (G6)
- blur (G7)
- undo and every other bound command (G3/G8)
- a non-IME selection change (G9)
- `set_document` (G17)

The next frame's invalidate (`ED/element.rs:216`) then discards. Blur leaves no focused handler, so the discard
happens on the next focused frame. The dead-key state is harmless while unfocused.

## 5. iPhone (gpui-mobile, `vendor/gpui-mobile`)

### 5.1 What gpui-mobile provides
- **No UITextInput on GPUI's document.** A hidden `GPUITextInputView` (a UITextView subclass, 1×1 at (0,0),
  alpha 0.01, `GM/ios/window.rs:688-697`) is the first responder. Its scratch document holds only the current
  composition (`:258-261`). `end_edit` (`:275-349`) diffs it:
  - Marked text → `replace_and_mark_text_in_range(None, scratch, Some(selectedRange))` (`:316-323`). The range is
    always `None`, so it relies on the handler's marked-range fallback.
  - Marked text ending → `replace_text_in_range(None, text)` + `unmark_text()` (`:333-338`).
  - Committed plain text: the scratch is cleared, then `handle_text_input` (`:1064-1138`). That tries
    `dispatch_text_input`, then Return → `enter` key down (pile patch, `:1086-1098`), then
    `replace_text_in_range(None, text)` (`:1101-1107`).
  - Overrides: `insertText:`, `setMarkedText:`, `setAttributedMarkedText:`, `unmarkText`, `replaceRange:withText:`
    and `deleteBackward` (`:351-417`, `:450-465`).
  - Backspace with an empty scratch → a `backspace` KeyDown (`:1140-1162`). Held Backspace is fixed by
    `_selectionAtDocumentStart` asking `selected_text_range` (`:420-447`, `:1171-1179`).
- **Traits**: `setAutocorrectionType: 1` (= `UITextAutocorrectionTypeNo`) and `setAutocapitalizationType: 0` (none)
  (`GM/ios/text_input.rs:19-32`). **Autocorrect is off.** Predictive text and dictation see only the scratch
  buffer, which is empty after each commit, so they have no document context [INFERENCE]: suggestions insert
  rather than replace, and dictation can only insert at the caret.
- **No geometry or selection flow**: there are no calls to `bounds_for_range`, `character_index_for_point`,
  `set_selected_text_range`, `element_bounds` or `text_input_editable_range` in `GM/ios` (grep; only Android calls
  `bounds_for_range`, `GM/android/window.rs:80`). `update_ime_position` is a no-op (`GM/ios/window.rs:1637-1639`),
  so the candidate bar, marked-text UI and dictation UI anchor to the 1×1 view at the top left [INFERENCE].
- **No UITextInteraction**: no system loupe, handles or edit menu.
- **Touches** → `PlatformInput::Touch` → GPUI's gesture recognizer (tap synthesis, long press, pan) via
  `FlingGuard` (`GM/ios/window.rs:908-962`). Each new contact sends `unmarkText` to the scratch view first
  (`:922-927`), which commits any composition through `end_edit`, so iOS needs no discard patch.
- **Keyboard**: `show_soft_keyboard`/`hide_soft_keyboard` and hide on `FocusLost` (pile patch, `:1351-1363`). GPUI's
  `Window::request_virtual_keyboard` is at `G/window.rs:2963`.

### 5.2 gpui-base `touch_selection` geometry (`GB/touch_selection.rs`, Apache-2.0, `vendor/gpui-base/Cargo.toml:34`)
Public, exported at `GB/lib.rs:215`:
- `SelectionEdge {Start, End}` with `opposite()` (`:16-30`).
- `TouchSelectionSnapshot` and its getters (`:41-136`). Its constructors are `pub(crate)`, so pile-editor can't
  build one.
- `TouchHandle` (`:145-187`):
  - `HIT_SIZE` 44 px, `KNOB_SIZE` 10, `BAR_WIDTH` 2, `EXTENT` 12;
  - `hit_bounds(edge, caret)`;
  - `paint(edge, caret, color, window)`: a bar plus a round knob above the start or below the end.

Crate-private:
- `caret_line_box`, `caret_in_view` (`:189-205`);
- `EdgeDrag` (`:211-237`), which keeps the finger→caret offset for the whole drag.

The behaviour lives in `GB/input/base/touch.rs`:
- `on_long_press` (`:163-228`): word under the finger, sweep by word, release opens the menu, whitespace places the
  caret.
- `begin_edge_drag`/`update_edge_drag`/`extend_edge_drag_to`/`end_edge_drag` (`:230-313`): a handle never collapses
  the selection; passing the other end swaps them; autoscroll at the edges.
- Menu lifecycle (`:77-160`).
- Wiring: `window.on_mouse_event(|e: &LongPressEvent, …|)` + `window.capture_long_press(&state)` +
  `prevent_default` (`GB/input/base/element.rs:468-495`).
- Keyboard on touch press: `request_virtual_keyboard` when `GlobalState::is_touch_press` (`GB/input/base/state.rs:2596-2600`,
  `GB/global_state.rs:62-66`).
- `LongPressEvent { phase, start_position, position }` is at `G/gestures.rs:406-424`.

**D18 conflict:** pile-editor depends on GPUI only (`crates/pile-editor/Cargo.toml`, "not gpui-kit"), so it can't
call gpui-base. Options:
- (a) Re-implement the roughly 40 lines of geometry (`TouchHandle::paint`/`hit_bounds`, `EdgeDrag`, `caret_in_view`)
  in pile-editor with attribution (Apache-2.0 allows it). **Recommended.**
- (b) Add a gpui-base dependency, which breaks D18.

The gesture logic is not reusable (it is tied to `InputBaseState`) and is re-expressed over pile's `range_for` /
`select_pointer` (`ED/editor.rs:913-930`) and `rects_for_range`.

### 5.3 What E4 item 4 needs
1. **The same handler under gpui-mobile.** It works as is for compositions (None-range fallback ✓) and commits ✓.
   Return arrives as an `enter` KeyDown, so pile's Enter binding gets list continuation ✓. The editor must call
   `window.request_virtual_keyboard()` on a touch-originated press. A `MouseDownEvent` carries no touch flag
   (`G/interactive.rs:148-163`), so pile tracks the last `TouchEvent` itself, as gpui-base's `last_touch` does
   [INFERENCE that tap → MouseDown].
2. **Long press, handles and edit menu in pile-editor:**
   - On `LongPressEvent` Started: word at the point, with `capture_long_press`. On Moved: extend by word. On Ended:
     open the menu.
   - Handles: paint per §5.2(a) at `bounds_for_offset(from|to)`. Their hit boxes take a `TouchDragEvent`; map the
     finger with `EdgeDrag`, then `hit`.
   - The menu is drawn by pile, like the right-click menu, and anchored to `bounds_for_range(selection)`.
   - The handles go away when anything else moves the selection (gpui-base rule, `touch.rs:9-13`).
3. **Autocorrect, predictive text and dictation as ordinary replacements need a gpui-mobile patch.** Today they
   can't reach document text (§5.1). The patch mirrors `text_input_editable_range` (G1: the active block) into the
   scratch UITextView, modelled on gpui-pre-web's `ime_mirror.rs` (`R/gpui-pre-web-0.3.8/src/ime_mirror.rs:1-40`,
   `:360-410`):
   - write the window text and `selectedRange` on selection or layout change, coalesced to one write per turn;
   - in `end_edit`, diff the old and new scratch and send `replace_text_in_range(Some(block_start + diff), new)`;
   - turn autocorrection on (trait 2 or default);
   - move the text view's frame to `bounds_for_range(selection)` in `update_ime_position`, so the candidate and
     dictation UI sit at the caret.

   That patch is the real cost of item 4. Without it, autocorrect stays off and dictation only inserts. pile's side
   is G12 (replacements map the caret).

## 6. Headless test design

Use the existing harness: `ime(&mut h, |ed, w, cx| …)` (`ED/tests.rs:736-740`) calls handler methods and then draws
a frame. `h.press` and `h.input` dispatch keys (`:97-117`). Ranges below are UTF-16 as the platform passes them;
documents are shown with `|` for the caret and `[..]` for the marked text.

Shorthand:
- `mark(r, text, sel)` = `replace_and_mark_text_in_range`
- `ins(r, text)` = `replace_text_in_range`
- `unmark()`

**The call sequences per IME are [INFERENCE] until recorded.** First task of E4: a logging `EntityInputHandler` in
the pile-editor example app (a probe under `/tmp`), recording each matrix row on a real Mac, then pasting the logs
into these tests.

### 6.1 Japanese (Kotoeri, romaji) kana → kanji, candidate replacement
Start: `ab|`.
1. `mark(None,"n",1..1)` → `ab[n]|`, marked utf16 2..3
2. `mark(None,"に",1..1)` → `ab[に]|`
3. `mark(None,"にほn",3..3)` → `ab[にほn]|`
4. `mark(None,"にほん",3..3)` → `ab[にほん]|`, reveal frozen (assert `Freeze::Composing`)
5. Space: `mark(None,"日本",0..2)` → `ab[日本]`, selection bytes 2..8 (the clause)
6. Space again (next candidate): `mark(None,"二本",0..2)` → `ab[二本]`
7. Return: `ins(None,"二本")` → `ab二本|`, `marked_range()==None`, undo depth +1

Then:
- ⌘Z → `ab|`; ⌘Z → empty.
- Multi-clause variant: `mark(None,"日本語を",0..3)` then `mark(None,"日本語を",3..4)`. The selection moves to the
  second clause and the text doesn't change.
- Reconversion: from `ab日本|`, `mark(Some(2..4),"にほん",3..3)` starts over committed text. Then `mark(None,"",…)`
  → `ab日本`, with the selection and undo depth unchanged.
- Esc: `mark(None,"",0..0)` cancels to the pre-composition state with no undo step (existing test `:759-768`).

### 6.2 Chinese Pinyin
Start: `|`.
1. `mark(None,"z",1..1)` … `mark(None,"zhong guo",9..9)` (Pinyin shows syllable spaces) → `[zhong guo]`
2. Candidate `1`: `ins(None,"中国")` → `中国|`, one undo step
3. Partial commit (pick the first word only): `ins(None,"中")` then `mark(None,"guo",3..3)` → `中[guo]|`. Then
   `ins(None,"国")` → `中国|`. Expect two undo steps today; one if G13 coalesces.
4. Shift (commit Latin): `ins(None,"zhongguo")` → `zhongguo|`, **no auto-pair or input rule** (`zhongguo` is plain;
   use `**` to probe: `mark(None,"*",…)`, `ins(None,"*")` → `*`, not `**`)

### 6.3 Korean 2-set, commit-on-next-syllable
Start: `|`.
1. `mark(None,"ㅎ",1..1)` → `[ㅎ]`; `mark(None,"하",1..1)`; `mark(None,"한",1..1)` → `[한]`
2. Next jamo ㄱ: `ins(None,"한")` then `mark(None,"ㄱ",1..1)` → `한[ㄱ]|`
3. Batchim moves to the next syllable: from `[한]`, typing ㅏ gives `ins(None,"하")` then `mark(None,"나",1..1)` →
   `하[나]|`
4. Space: `ins(None,"나")` then `ins(None," ")` (or keymap) → `하나 |`
5. Backspace during composition (the IME decomposes): `mark(None,"하",1..1)`
6. Undo: per G13 decision. Assert either one step per syllable (today) or one per word (coalesced).
7. Click while `[ㄱ]`: mouse-down → `한ㄱ` committed, marked None (G6)

### 6.4 Dead keys (US International; also US ⌥E)
- `´`+`e`: `mark(None,"´",1..1)` → `[´]`; `ins(None,"é")` → `é|`, one step, no auto-pair.
- Backtick + space: `mark(None,"`",1..1)`, `ins(None,"`")` → `` `| ``, **not** ` `` ` (auto-pair bypass;
  #13838/#52591).
- **#62058 regression**: `x|y` → `mark(None,"`",1..1)` → `x[`]y`; mouse-down at the end → marked None (G6), doc
  `` x`y ``. Then `ins(None,"a")` → `` x`ya| ``, not at the old position. On a Mac the matrix confirms that AppKit
  dropped its state (§4).
- Enter with a pending accent: `ins(None,"´")`, then the `enter` key → `´` committed and list continuation applies
  normally. With a live composition, `h.press("enter")` must commit first (G3): `- a[´]` + Enter → `- a´\n- |`.
- ⌘Z with a live composition (G8): `ab[か]` + ⌘Z → `ab|`, nothing marked.

### 6.5 Emoji picker
- `ab|`: `ins(None,"😀")` → `ab😀|`. `selected_text_range` = 4..4 (UTF-16 surrogates) and bytes 6.
- Over a selection `a[bc]d`: `ins(Some(1..3),"😀")` → `a😀|d`.
- `bounds_for_range` on the inserted range has width > 0.

### 6.6 Dictation replacing a range
- `hello wrld|` → `ins(Some(6..10),"world")` → `hello world|`, one step, the caret stays at the end (G12).
- With the caret elsewhere, `hello| wrld` → the same call → `hello| world` (G12: the caret maps, it isn't moved).
- No input rules fire on a range replacement that starts at a line start (`ins(Some(0..0),"- ")` stays text and
  doesn't create a list).

### 6.7 Autocorrect replacement
`teh |` → `ins(Some(0..3),"the")` → `the |`, the caret after the space (G12), one undo step that ⌘Z reverts to
`teh `.

### 6.8 Geometry and contract tests (no IME)
- `text_input_editable_range` with the caret in block 2 of `# a\n\nbody\n` returns block 2's UTF-16 range (G1).
- `bounds_for_range` over a marked range that wraps onto two rows: height ≥ 2 line heights, `x` = the min of the
  rows (G-OK; guards against #59636).
- `bounds_for_range` for a range above the view → `None`.
- `character_index_for_point` on the hidden `**` of `**bold**` (caret outside, so concealed) → the index of the left
  source position (G10).
- `text_for_range` with a range splitting a surrogate pair → `adjusted` snaps to the char start (`text.rs:177`).
- G5: `mark(None,"a\nb",…)` commits instead of marking. A selection across two blocks + `mark` → the delete is one
  step and the composition lies in one block.
- Read-only: `accepts_text_input == false` and `selected_text_range(false) == None` (G15).

### 6.9 iOS-shaped sequences (headless; gpui-mobile's call pattern)
- Composition: `mark(None,…, Some(sel))` repeated, then `ins(None,text)` + `unmark()` → one commit; `unmark` is a
  no-op afterwards.
- Return: `h.press("enter")` (gpui-mobile sends an `enter` KeyDown) → list continuation.
- Backspace: `h.press("backspace")`.
- Long press: `cx.simulate_event(LongPressEvent{phase,start_position,position})` + draw (pattern at
  `GB/input/base/touch.rs:375-390`). Started selects the word, Moved extends by word, Ended opens the menu.
  Handle-drag tests mirror `touch.rs:480-584` (moves one end; swaps past the other; goes away on another selection
  change).

### 6.10 Headless vs device

| Item | Headless (GPUI test platform) | Needs a real Mac | Needs an iPhone |
|---|---|---|---|
| Handler semantics §6.1–6.9 | yes | — | — |
| Real IME call sequences | — | record via the logging probe | record (UIKit through the scratch view) |
| `discardMarkedText` effect (#62058) | no (no AppKit) | yes | n/a (touch sends `unmarkText`, `GM:922-927`) |
| Candidate window placement (`firstRect`) | the `bounds_for_range` value only | yes | yes (needs the §5.3 frame patch) |
| Long press, handles, menu | yes (`LongPressEvent`, `TouchDragEvent`) | — | feel and haptics |
| Autocorrect, predictive, dictation | handler side (G12) only | yes | yes, only after the §5.3 mirror patch |

### 6.11 Manual matrix (headful example app, then pile at E5)
Rows run on macOS:
1. Kotoeri romaji (6.1, including reconversion)
2. Kotoeri kana input
3. Google Japanese Input (#64687 crash watch)
4. Pinyin Simplified (6.2)
5. Zhuyin
6. Korean 2-set (6.3)
7. US International: `´e`, `` ` ``␣, `` ` ``+click elsewhere then `` ` `` (#62058), `¨u`, `^o`
8. ABC Extended ⌥E e
9. press-and-hold accent menu (`e` held → 2)
10. emoji picker ⌃⌘Space (6.5)
11. dictation (insert, then "replace X with Y" if offered)
12. Edit → Substitutions → Correct spelling automatically (6.7)

For each row:
- the candidate window sits under the marked text, and moves when the text wraps;
- the underline is visible;
- reveal doesn't jump;
- ⌘Z and Esc behave as in §6;
- clicking or ⌘-tabbing away mid-composition leaves no stray text.

iPhone (device):
1. long-press selection
2. handle drag across lines and past the other handle
3. edit menu Cut/Copy/Paste/Select All
4. Japanese and Pinyin keyboards
5. Return in a list
6. held Backspace
7. dictation
8. autocorrect and predictive (expected **off or insert-only** until the §5.3 patch lands; the gate in E4 requires
   the patch)
