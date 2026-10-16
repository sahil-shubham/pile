# Vendored crates

Copies of published crates with small pile patches, wired in with `[patch.crates-io]` in the workspace
`Cargo.toml`. Each was committed pristine first (straight from crates.io), so `git log -p vendor/<crate>`
shows exactly what pile changed. Every patch is meant to go upstream; when it lands, delete the copy.

| Crate | Version | Upstream commit | Patch | Why |
|---|---|---|---|---|
| `gpui-kit` | 0.7.3 | longbridge/gpui-kit `67265a3` | Don't force `runtime_shaders` on `gpui_platform` | Ship precompiled Metal shaders (needs Xcode's Metal toolchain at build time) instead of compiling ~1,900 lines of shader source on first launch (~310 ms) |
| `gpui-base` | 0.7.3 | longbridge/gpui-kit `67265a3` (`crates/base`) | `set_cursor_blink`, `set_cursor_width` on inputs | A caret that doesn't blink (and doesn't repaint twice a second while idle), and a fat/thin caret |
| `gpui-base` | 0.7.3 | same | `set_value` forgets the old text's layout | A caret set right after new text was scrolled to by the old text's layout and clamped to its height, so opening a long note at a line far down (from search) left the caret out of view when you came from a short note |
| `gpui-base` | 0.7.3 | same | `begin_undo_group` / `end_undo_group` on inputs (an app-held bracket in `UndoManager`) | Vim's `u` takes back a whole Insert session, with the `o` or `cw` that started it, as one step; undo, redo and new text end the group, and ending it never closes a bracket the editor opened inside it |
| `gpui-base` | 0.7.3 | same | `WrappingIndent::Markdown`: continuation rows hang past a list or quote marker (`- `, `1. `, `- [ ] `, `> `) | A wrapped list item reads as one block, under its text, instead of starting again under its dash |
| `gpui-base` | 0.7.3 | same | Indent guides span every row of a wrapped line; a blank line keeps only the guides shared by the lines with text above and below it (`indent_guide_depths`, exported so pile tests it) | The guide beside a wrapped item had a gap on its second row, and guides ran on through blank lines to the next heading or the end of the page |
| `gpui-base` | 0.7.3 | same | `insert_from_elsewhere`: text inserted at an offset without moving the carets, selections or IME marked text, and without an undo step; the undo and redo history is moved past it (`UndoManager::map_insert`; a recorded insertion it lands inside is split in two). The view follows the caret only if it was in view | An agent's answer streams into a thread note while you type there: your caret stays put, the end stays in view while you're at it, and ⌘Z / `u` undo only your edits (`PLAN-threads.md` T1; tests in `crates/pile/tests/elsewhere.rs`, `threads.rs`). Text inserted above the view still pushes what's on screen down |
| `gpui-base` | 0.7.3 | same | `display_row_count()` and `visible_byte_range()` on inputs; `range_to_bounds` is `None` for text above the laid-out lines (it reported the first visible line's place) | A thread card is as tall as its note's wrapped rows on the frame the text changes (it lagged a frame and jumped); a thread's dot and a note's author bars stop sitting on the top line when their text is scrolled above it (`crates/pile/tests/threads.rs`, the gpui-base test `test_range_to_bounds_is_none_above_the_view`) |
| `gpui-base` | 0.7.3 | same | A touch press on an editable input calls `Window::request_virtual_keyboard` | On iOS a tap in the page brings up the keyboard, as in any app; mouse presses don't (`crates/pile-ios/ios/UITests`) |
| `gpui-pre-mobile` | 0.1.0 | longbridge/gpui-mobile `c24a130` (git, patched with `[patch."https://github.com/longbridge/gpui-mobile"]`) | `IosWindow` implements `show_soft_keyboard` / `hide_soft_keyboard`, and hides the keyboard when the last text input loses focus | GPUI's own keyboard requests reach UIKit; upstream only shows it when the app calls `gpui_mobile::show_keyboard` itself. Also known upstream and unfixed: building without `camera` and `video_player` fails ([PR #15](https://github.com/longbridge/gpui-mobile/pull/15), closed unmerged), so `crates/pile-ios` keeps both on |

Upgrading gpui-kit: copy the new versions over these folders in one commit (with `.cargo_vcs_info.json`, without
`Cargo.lock` and `target/`), then re-apply the patches in the next with `git diff <last pristine commit> HEAD --
vendor/gpui-base vendor/gpui-kit | git apply --3way`, and check whether upstream already took them. 0.7.1 → 0.7.3
(2026-10-16, gpui-pre 0.3.8 → 0.3.9, the snapshot `gpui-pre-mobile` builds on) applied every patch cleanly.
