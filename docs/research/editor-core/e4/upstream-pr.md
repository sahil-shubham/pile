# Upstream PR: tell AppKit to discard marked text the app has ended (zed #62058)

For `zed-industries/zed`, `crates/gpui_macos` (the code gpui-pre 0.3.9 snapshots as `gpui-pre-macos`, zed
`93d7456`). pile carries the same change as a vendor patch (`vendor/gpui-pre-macos`, `vendor/README.md`); this is the
text to open the PR with. Written 2026-10-24. The diff below applies cleanly to zed `f16f965` (`git apply --check`
in `~/ref/zed`, 2026-10-24); it is pile's patch with pile's comment prefixes taken out.

Not yet sent: opening it is Sahil's call (it goes out under his account). Until it lands, pile keeps the vendored
copy; when it lands (or gpui-pre takes it), delete `vendor/gpui-pre-macos` and its `[patch.crates-io]` line.

---

**Title:** gpui_macos: discard AppKit's marked text when the app ends a composition

**Body:**

Closes #62058.

AppKit keeps its own composition state for a text input client (a pending dead key, a candidate list) until the
client is sent `insertText:` or `unmarkText`, or the input context is told `discardMarkedText`. GPUI never sends
`discardMarkedText` (no use anywhere in `gpui_macos`), so when an editor ends a composition itself the context
keeps composing:

1. With US International, type `` ` `` (the dead key is marked text).
2. Click somewhere else in the editor, which ends its composition at the click (its marked range is gone).
3. Type `a`. AppKit still holds the pending backtick and commits it with the next key, at the old position (as
   #62058 reports).

The same applies wherever the app ends a composition itself: focus loss, undo with text marked.

**Change.** The window tracks whether AppKit holds marked text: set by a non-empty `setMarkedText:`, cleared by
`insertText:`, `unmarkText` and an empty `setMarkedText:`. In the task `update_ime_position` already spawns (it
sends `invalidateCharacterCoordinates`), when AppKit holds marked text and the focused handler reports no marked
text (`marked_text_range()` is `None`), or no handler is installed, the view's input context gets
`discardMarkedText`. Editors already call `Window::invalidate_character_coordinates` after selection changes
(Zed: `editor/src/selection.rs`), so they get the fix with no change: ending the composition is enough.

The check runs in the spawned task on purpose: there the input handler is back in the window state and the `App`
isn't borrowed. Inside `update_ime_position` itself the handler has been taken out (`Window::
invalidate_character_coordinates` takes it to compute bounds), and asking from `set_input_handler` would re-enter
the `App` borrow.

**Alternative** (if an explicit API is preferred): `PlatformWindow::discard_marked_text()` plus
`Window::discard_marked_text()`, called by the editor on mouse-down, blur and undo. That needs changes in `gpui` and
every platform crate, and every editor has to remember to call it; the rule above needs neither.

**Testing.** The test platform has no AppKit, so this is checked by hand. [Fill in before sending: none of these has
been run yet; they are rows 7 and 1–6 of pile's manual matrix, `e4/ime.md` §6.11.]
- US International: `` ` ``, click elsewhere, `a` → `a` at the click and `` ` `` left where it was typed (the bug as
  #62058 reports it: the backtick lands at the old position).
- US International: `´`, ⌘Z → nothing composed; then `e` → `e`.
- Kotoeri: type `nihon`, click elsewhere → `にほん` stays; the next keys compose at the click.
- Pinyin, Korean 2-set, emoji picker, dictation: unchanged.

---

```diff
--- a/crates/gpui_macos/src/window.rs
+++ b/crates/gpui_macos/src/window.rs
@@ -691,6 +691,11 @@
     previous_modifiers_changed_event: Option<PlatformInput>,
     keystroke_for_do_command: Option<Keystroke>,
     do_command_handled: Option<bool>,
+    // Whether AppKit's input context holds marked text, i.e. a non-empty `setMarkedText:` came since
+    // the last `insertText:`, `unmarkText` or empty `setMarkedText:`. When the app ends its composition on its
+    // own (a click, focus loss, undo) the context has to be told, or a pending dead key lands at the old place
+    // (#62058). See `discard_marked_text_if_ended`.
+    appkit_marked: bool,
     external_files_dragged: bool,
     // Whether the next left-mouse click is also the focusing click.
     first_mouse: bool,
@@ -1133,6 +1138,7 @@
                 previous_modifiers_changed_event: None,
                 keystroke_for_do_command: None,
                 do_command_handled: None,
+                appkit_marked: false,
                 external_files_dragged: false,
                 first_mouse: false,
                 app_owns_titlebar_drag,
@@ -2135,9 +2141,18 @@
     }
 
     fn update_ime_position(&self, _bounds: Bounds<Pixels>) {
-        let executor = self.0.lock().foreground_executor.clone();
+        let (executor, closed) = {
+            let lock = self.0.lock();
+            (lock.foreground_executor.clone(), lock.closed.clone())
+        };
+        // The task runs after the frame, with the input handler back in place and the app unborrowed,
+        // so it can ask the app whether it still has marked text (`discard_marked_text_if_ended`).
+        let state = Arc::downgrade(&self.0);
         executor
             .spawn(async move {
+                if let Some(state) = state.upgrade() {
+                    if_window_not_closed(closed, || unsafe { discard_marked_text_if_ended(&state) });
+                }
                 unsafe {
                     let input_context: id =
                         msg_send![class!(NSTextInputContext), currentInputContext];
@@ -3446,6 +3461,8 @@
 
         let text = text.to_str();
         let replacement_range = replacement_range.to_range();
+        // An insert ends AppKit's marked text.
+        get_window_state(this).lock().appkit_marked = false;
         with_input_handler(this, |input_handler| {
             input_handler.replace_text_in_range(replacement_range, text)
         });
@@ -3470,15 +3487,47 @@
         let selected_range = selected_range.to_range();
         let replacement_range = replacement_range.to_range();
         let text = text.to_str();
+        // AppKit holds marked text until an insert, an unmark or an empty update.
+        get_window_state(this).lock().appkit_marked = !text.is_empty();
         with_input_handler(this, |input_handler| {
             input_handler.replace_and_mark_text_in_range(replacement_range, text, selected_range)
         });
     }
 }
 extern "C" fn unmark_text(this: &Object, _: Sel) {
+    // AppKit's marked text is accepted.
+    unsafe { get_window_state(this) }.lock().appkit_marked = false;
     with_input_handler(this, |input_handler| input_handler.unmark_text());
 }
 
+/// Tells the view's input context to drop marked text that the app no longer has.
+///
+/// AppKit keeps its own composition state (a pending dead key, a candidate list) until it is sent `insertText:`
+/// or `unmarkText`, or told with `discardMarkedText`. An app that ends a composition itself (on a click, focus
+/// loss or undo) had no way to tell it, so the next key composed against the old state and landed at the old
+/// position (#62058). The rule needs no new API: when AppKit marked something and the app's
+/// handler reports no marked text (or no handler is installed), the marked text is discarded.
+unsafe fn discard_marked_text_if_ended(state: &Arc<Mutex<MacWindowState>>) {
+    let (view, marked) = {
+        let lock = state.lock();
+        (lock.native_view, lock.appkit_marked)
+    };
+    if !marked {
+        return;
+    }
+    let this = unsafe { view.as_ref() };
+    let app_marked = with_input_handler(this, |handler| handler.marked_text_range()).flatten();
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
 extern "C" fn attributed_substring_for_proposed_range(
     this: &Object,
     _: Sel,
```
