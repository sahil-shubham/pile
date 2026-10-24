# E5 parity: every use of today's editor, what replaces it, what's missing, the build order

Research for PLAN-editor E5 (2026-10-24). Line numbers are as of this date. `ED` = `crates/pile-editor/src`,
`PM` = `crates/pile-markdown/src`, `P` = `crates/pile/src`, `T` = `crates/pile/tests`. Builds the inventory in
`e3/interaction.md` §6.1 (written before pile-editor existed) against the editor as it now is. D26's frontmatter
fold is a separate study (E5Fold) and only its consequences for pile are listed here.

## 0. Summary

- pile does not depend on `pile-editor` or `pile-markdown` yet (`P/../Cargo.toml`); `pile-ios` already does, for
  `editor_demo.rs` only.
- The gpui-base editor is used in **one** place, `Pad` (`P/pad.rs:350-372`); a thread card is an embedded `Pad`
  (`pad.rs:331`), so the switch covers the page and every card at once. `quick_open.rs`, `settings_page.rs`,
  `agent.rs` use single-line `InputState`s and **stay on gpui-base**.
- Of the host API in D18/§6.3, these **exist** in `ED/editor.rs`: `new` (245), `text` (312), `selection` (316),
  `version` (320), `marked_range` (341), `bounds` (346), `scroll_top`/`at_top` (355/359), `content_height` (364),
  `visible_range` (374), `visible_rows` (386), `bounds_for_range` (393, `None` when not laid out), `bounds_for_offset`
  (405), `dispatch` (456), `run` (474), `apply_external` (482), `set_document` (489), `set_selection` (506),
  `scroll_into_view` (512), `set_style` (517), `set_view_config` (526), `set_config` (533, carries `read_only`),
  `history_barrier` (550), `set_host_marks` (554), `paste` (1207), `selected_text` (1223), `type_text` (1230);
  `EditorEvent::{Changed, SelectionChanged, Scrolled, Focused, Blurred, SecondaryClick, LinkClicked}` (38-51);
  `CaretShape::{Bar, Block, Hidden}` (`ED/style.rs:22`); touch selection/handles/menu (`ED/touch.rs`).
- **Missing** (each specified in §2): a history *group* (Vim Insert = one undo step), `undo`/`redo` callable by the
  host, a `ParserFault` event, unstyled mode (big and non-Markdown files), source mode, a display transform (private
  mode), `HostMark` text colour (thread quote marks), the frontmatter fold (D26, E5Fold), an accessibility role/value,
  a way for the host to handle image paste/drop before the editor, rows-based card height, host-side Edit-menu
  forwarding.

## 1. Inventory: today → replacement → tests

"Tests" = the flow tests (`T/*.rs`) that exercise it today and must stay green; **none** = no flow test, add one.

### 1.1 Construction, document, read-only, unstyled

| Today | Where | New editor | Tests |
|---|---|---|---|
| `EditorState::new().language(MARKDOWN).soft_wrap(true).wrapping_indent(Markdown).line_number(false).folding(false)` | `pad.rs:350-357` | `MarkdownEditor::new(text, config, style, window, cx)` (`editor.rs:245`); wrap and hanging indent are layout's | every flow; `indent.rs::a_wrapped_list_item_hangs_under_its_text` |
| `.scroll_beyond_last_line(12 / CARD_ROOM)` | `pad.rs:358` | `ViewConfig::overscroll` (`editor.rs:75-80`, pixels: rows × line height) | `threads.rs::the_card_grows_as_you_write_and_keeps_room_under_the_caret` |
| `.cursor_surrounding_lines(CARD_ROOM+1)` in cards | `pad.rs:359-362` | `ViewConfig::scroll_margin` | same; `threads.rs::a_long_answer_keeps_the_end_in_view` |
| `EDITOR_INSET_LEFT/RIGHT` (gpui-base's gutter margins) in the column maths | `pad.rs:177-180`, `Column` `pad.rs:1008` | `EditorStyle::padding`/`max_width` (`ED/style.rs`); delete the insets | `open.rs::the_column_fits_the_page_at_every_width` |
| `set_highlighter_factory(MarkdownHighlighter)` | `pad.rs:363-369` | gone: pile-markdown parses (delete `MarkdownHighlighter`, `markdown.rs:434-506`) | every styled flow |
| `load`: `set_highlighter(lang)`, `set_value(body)`, `set_readonly`, `set_selected_range(caret)`, `end_undo_group` | `pad.rs:965-978` | `set_document(Text, Selection)` (resets history, reveal, scroll, host marks) + `set_config(Config{read_only})` | `open.rs` (all), `notes.rs`, `flows.rs::quitting_and_coming_back_restores_the_page_exactly` |
| Files > 10 MB (`LARGE`, `pad.rs:76`): read-only, `"text"` highlighter, notice | `pad.rs:878-885, 963-967` | read-only exists; **unstyled is missing** (§2.4) | **none** (add `open.rs`: an 11 MB file opens read-only, unstyled, with the notice) |
| Non-Markdown files (`styled = is_markdown(path)`) shown unstyled | `pad.rs:876, 963` | **missing**, same as above | `open.rs::files_outside_the_pile_open_in_a_window_for_their_folder` (partly) |
| Read-only when there's no `Doc` | `pad.rs:942` | `Config::read_only` (`PM/state.rs:67`) | `open.rs::files_that_are_not_text_or_not_pile_pages` |
| `body()` = editor value; `Doc` hands only the body (pile frontmatter cut off) | `pad.rs:635`, `doc.rs:180, 315` | whole file + D26 fold (E5Fold). **pile must translate offsets** (§3) | `flows.rs`, `midnight.rs`, `devices.rs`, `history.rs` |

### 1.2 Events, the edit log and the writer

| Today | Where | New editor | Tests |
|---|---|---|---|
| `InputEvent::Change` → `changed()` (batch, tick), `hush`, `update_link_menu(true)`; `elsewhere_events` counter to tell agent/merge changes apart | `pad.rs:378-389, 1382-1408` | `EditorEvent::Changed { changes, origin, version }`; `origin.remote` replaces the counter (`PM/transaction.rs:95-116`) | `flows.rs` (all), `notices.rs::...goes_after_a_few_seconds_or_once_you_type`, `links.rs::the_list_shows_notes_as_you_type...` |
| `InputEvent::Blur` → `flush_and_save` | `pad.rs:390` | `EditorEvent::Blurred` | `flows.rs::a_crash_mid_sentence_loses_nothing_that_was_logged` |
| `observe_in` comparing `(selected_range, scroll_offset)` → `stirred`, `update_preview`, `update_link_menu(false)` | `pad.rs:396-405` | `SelectionChanged` + `Scrolled` | `flows.rs::a_still_caret_says_when_its_line_changed...`, `links.rs::moving_the_caret_narrows_the_name...` |
| `flush`: `value().to_string()`, `log::diff(last_body, body)` → **one** op → `ages.replace`, `map_answer_place`, `map_page_threads`, `writer.update(body)`; writer → `Doc::update(body)` → `page.set_body` → `DocLog::record(text)` diffs **again** | `pad.rs:1434-1470`; `writer.rs:156`; `doc.rs:344-388`; `log.rs:213, 873` | Keep a `Vec<ChangeSet>` (or composed `ChangeSet`) per batch from `Changed`; on flush send `changes.iter_sequential()` (`PM/change.rs:371`) as `log::Op`s: new `Writer::apply(ops, src, t0)` → `Doc::apply(ops)` → `DocLog::record_ops(ops)` (no diff, no whole-body `String` per 100 ms). `last_body` goes. ages/threads map each op | `flows.rs::a_morning_of_writing_ends_up_on_disk_and_in_history`, `elsewhere.rs::the_log_says_who_wrote_what`, `history.rs` |
| `Src` tagging via `tag()`: `Key` default, `Paste` (`pad.rs:1790, 2818`), `Undo`/`Redo` (capture_action, `pad.rs:2812-2813`), `Aid` (`pad.rs:2054`), `Agent`/`Meta` (`insert_elsewhere`) | `pad.rs:1849-1856` | derive from `origin.user_event` (`PM/transaction.rs:18-30`): `Input(Paste/Drop)`→Paste, `Undo`/`Redo`, `Structure(_)`→Aid, `Agent`→Agent; `Meta` stays host-known (pile called `apply_external` itself, so it tags the batch around the call as today). Delete the `capture_action` tagging | `elsewhere.rs::the_log_says_who_wrote_what`, `flows.rs::pasting_a_block_is_recorded_as_a_paste` |
| First keystroke of a day page creates the file + frontmatter in `Doc::update` | `doc.rs:348-371` | with the whole file in the editor, a day page opens as `Page::day(date).text()` (deterministic, already folded); `Doc::apply` on the first op starts the log as now | `flows.rs::clearing_the_page_leaves_an_empty_page_not_a_missing_one`, `midnight.rs` |

### 1.3 Text from elsewhere: agent, other devices, reloads

| Today | Where | New editor | Tests |
|---|---|---|---|
| Agent stream / pile's own lines: `insert_from_elsewhere(offset, text)` (patched gpui-base) | `pad.rs:1858-1882`; callers `pad/thread.rs:638-639, 751` | `apply_external(ChangeSet::of([Edit::insert(at, text)], len), Origin::agent())` (`editor.rs:482`); `HistoryPolicy::Skip` maps history over it | `elsewhere.rs` (all 5), `threads.rs::a_thread_about_a_passage_answers_into_its_note`, `::writing_while_the_answer_streams_and_stopping_it`, `::a_long_answer_keeps_the_end_in_view` |
| "The view follows the end only if it was in view" (gpui-base patch row 7) | patch | **check**: `apply_external` maps scroll by the anchor (D12); following a streaming end is host work: after each chunk, if `bounds_for_offset(end)` was `Some` before, `scroll_into_view(end)` | `threads.rs::a_long_answer_keeps_the_end_in_view` |
| A composition survives the agent's text | gpui-base patch | `apply_external` → `state.update`; **verify** `Composition.marked` is mapped through external changes (`editor.rs:116-123`; ED test exists for IME vs external? if not, add) | `elsewhere.rs::a_composition_survives_the_agents_text` |
| Other devices: `take_in_elsewhere` → writer merge → `apply_elsewhere(ops)` = `delete_from_elsewhere`/`insert_from_elsewhere` per op | `pad.rs:1919-2032`; `sync.rs:298` | one `apply_external(ChangeSet::of(ops…), Origin::external())`; `unchanged` check uses `version` instead of comparing `value()` to `last_body` (`pad.rs:1979-1980`) | `devices.rs` (all 3), `history.rs::the_moment_before_a_merge_restores_the_page_without_it` |
| `Doc::body_ops`: merge ops reaching into pile's frontmatter become "whole body replaced" | `doc.rs:499-530` | deleted: the editor has the whole file, ops apply unchanged | `devices.rs` |
| External reloads (a file changed outside pile) | **only at open**: `Doc::open` reconciles and `opened_notice` (`pad.rs:2449-2462`); no live watcher on the open page (no `notify` in `P/`) | `set_document` at open as now. A live reload would be `apply_external(diff, Origin::external())`: **not in scope of parity** (no such feature today) | `flows.rs::edits_made_elsewhere_while_pile_was_closed_show_up`, `history.rs::writing_kept_aside_in_a_conflict...` |
| History restore: select all + `replace(body)` as one undoable edit | `pad/picker.rs:80-110` | `dispatch(TransactionSpec{ changes: replace 0..len, selection: at })` with `UserEvent::Structure("restore")` (or a minimal diff, so undo/ages keep untouched text) | `history.rs::history_lists_where_writing_paused_and_restores_a_moment_undoably`, `::restoring_the_page_as_it_is_changes_nothing` |

### 1.4 Writing aids that move into pile-markdown (delete from pile)

| Today | Where | New editor | Tests |
|---|---|---|---|
| Enter → `NewLine` → `markdown::on_enter` (`OnEnter::{Newline,Continue,End}`) via `edit()` | `lib.rs:124`, `pad.rs:2062-2088`, `markdown.rs:572-640` | `structure::enter` (`PM/commands/structure.rs:168`), bound by `ED/keymap.rs` | `flows.rs::lists_continue_and_end_themselves`; iOS `testReturnContinuesAList` |
| Tab / ⇧Tab → `IndentItem`/`OutdentItem` → `ListItem::parse` | `lib.rs:125-126`, `pad.rs:2090-2117`, `markdown.rs:508-570` | pile-markdown's Tab/⇧Tab list commands (D16) | `flows.rs::tab_nests_an_item_and_shift_tab_brings_it_back` |
| Vim `o`/`O` uses `on_enter` for the next prefix | `vim.rs:18` | call a pure pile-markdown helper (export `structure::continuation_prefix(state, line)` or keep `ListItem::next_prefix` in vim.rs until then) | `flows.rs::vim_keys_edit_the_page_through_the_log` |
| Highlights in colours: `highlight.rs` edits via `marks()` roles | `pad/highlights.rs:13-35`, `P/highlight.rs` | `PM/commands/inline.rs:319 highlight(state, Option<Colour>)`; drawn as `SpanKind::Highlight(Colour)` with `EditorStyle::highlights` | `flows.rs::highlighting_a_selection_in_colours_and_taking_it_away`; unit tests `P/highlight.rs` (9) move or go |
| Pasted bare address becomes a link | `links.rs` | `PM/commands/inline.rs:513 link`, `:534 paste` | `links.rs::a_pasted_bare_address_is_a_link_that_opens_in_the_browser` |

`markdown::marks()` (`markdown.rs:238`) has **other users** that are not the editor: `links.rs:436` (is the caret in
code?), `pad/link_menu.rs:138`, `pad/context.rs:53`, `pad/highlights.rs:27`, `pad.rs:2699` (block caret glyph style),
`quick_open.rs:1602` (the ⌘P preview, a `StyledText`). Page-side users switch to `editor.state().syntax()`
(`block_at`, `spans()`, `nodes()`; `PM/syntax/mod.rs:206-597`). `quick_open.rs` is not the editor: keep `marks()` for
it (and `tests/links.rs` uses `pile::markdown::{Role, marks}`), or move the preview onto pile-markdown's syntax later.
So E5.4 deletes the **highlighter, `on_enter`, `ListItem`, `OnEnter`**, not all of `markdown.rs`; its role tests
(14) stay for `marks()` (PLAN "What is already right": keep them).

### 1.5 Vim (`vim.rs`, 2,355 lines; `pad.rs:2139-2306`)

`vim.rs` is GPUI-free: `Vim::key(&Key, &Ctx{text: &str, selection, rows…}) -> Vec<Effect>` (`vim.rs:71-100, 133, 308`).
It stays; only `apply_vim` changes.

| Effect / need | Today | New editor | Tests |
|---|---|---|---|
| `Ctx`: `value().to_string()`, `selected_range()`, `visible_row_range().len()` | `pad.rs:2170-2172` | `text().to_string()` (as today, one copy per key), `selection().main()`, `visible_rows()` | `flows.rs::vim_*`, `links.rs::in_vim_the_list_is_for_insert_mode_and_gd_follows` |
| `Edit{range,text}`: `set_selected_range` + `replace` | `pad.rs:2256-2264` | `dispatch(TransactionSpec{ changes: replace(range,text), selection: cursor(range.start+len) })`, `UserEvent::Input(Type)` | `flows.rs::vim_keys_edit_the_page_through_the_log` |
| `Cursor(at)` / `Select{range, head}` + `scroll_to_offset(head)` | `pad.rs:2265-2272` | `set_selection(sel, false)` + `scroll_into_view(head, Autoscroll::Fit)` | `flows.rs::visual_mode_keeps_the_end_that_moves_in_view` |
| `Undo`/`Redo` via `window.dispatch_action(Undo)` | `pad.rs:2276-2290` | **missing host methods** `undo(cx)`/`redo(cx)` (§2.2); dispatching `markdown_editor::Undo` works only while focused | `flows.rs::vim_undo_takes_back_one_change_at_a_time`, `elsewhere.rs::vim_u_takes_back_the_insert_session_and_leaves_the_agents_text` |
| `RowDown`/`RowUp` via `MoveDown`/`MoveUp` actions | `pad.rs:2293-2294` | `markdown_editor::MoveDown/MoveUp` actions (`ED/keymap.rs:119-120`) or a host `run_layout` wrapper | `flows.rs::vim_keys_edit_the_page_through_the_log` (`gj`/`gk`) |
| Insert session = one undo step: `begin_undo_group` / `end_undo_group` (gpui-base patch row 3) | `pad.rs:459, 978, 2234, 2238` | `history_barrier()` only opens a step; **missing a group that holds** (§2.1) | `elsewhere.rs::vim_u_takes_back_the_insert_session...`, `flows.rs::vim_undo_takes_back_one_change_at_a_time` |
| Normal-mode block caret: editor caret painted in paper colour + pile's `paint_block_caret` overlay with the glyph re-drawn using `marks()` | `pad.rs:2307-2343, 2672-2766` | `CaretStyle{ shape: CaretShape::Block }` (`ED/style.rs:22`, painted `ED/element.rs:171-233`); delete `paint_block_caret`, `block_caret_at` | `flows.rs::the_block_caret_shows_on_scrolled_pages_and_after_switching_notes` (reads `block_caret_at`: port to the editor's caret rect or a `Pad::block_caret_at` built on `bounds_for_offset`) |
| Keys intercepted before the editor (`intercept_keystrokes`) | `pad.rs:486-505` | unchanged | all Vim flows |
| `/` search | vim.rs | unchanged (pure) | `flows.rs::vim_slash_searches_and_enter_runs_it` |

### 1.6 Overlays placed by geometry (`range_to_bounds` → `bounds_for_range`)

| Overlay | Where | New editor | Tests |
|---|---|---|---|
| `Pad::bounds_at(offset)` | `pad.rs:646-648` | `bounds_for_offset(pos, Assoc::After)` (`editor.rs:405`) | `threads.rs:574-618` |
| `input_bounds()` + `in_view` | `pad.rs:2520`, and every overlay | `bounds()` (`editor.rs:346`, `Option`) | `flows.rs:771`, `touch.rs:148` |
| Line age under a still caret (`line_age`, `paint_line_age`) | `pad.rs:1527-1545, 2768-2808` (`range_to_bounds` 2788) | `bounds_for_offset(line_end)` | `flows.rs::a_still_caret_says_when_its_line_changed_and_what_changed_it` |
| Image preview under the caret's line (`update_preview`, `paint_image_preview`) | `pad.rs:1557-1660, 2537-2650` (bounds 2555-2558; image ref found with `marks`, 2699) | `bounds_for_range(line)`; find the image with `SpanKind::Image` at the caret. E6 replaces it with in-flow images | `flows.rs::a_pasted_screenshot_is_kept_in_the_pile_and_shown`, `::copied_files_and_old_embeds_find_their_images` |
| `[[` list (`update_link_menu`, `link_token`, `render_link_menu`; `marked_text_range`) | `pad/link_menu.rs:81-145, 390-470` (bounds 401) | `bounds_for_offset(anchor)`, `marked_range()` (`editor.rs:341`); accepting: `dispatch(replace)` (`link_menu.rs:261-290`) | `links.rs` (all 11) |
| Thread dots (spot markers) | `pad/thread.rs:1098-1160` (bounds 1104, 1151-1155) | `bounds_for_offset` | `threads.rs::a_thread_sits_on_its_text_and_opens_as_the_caret_comes_to_it` |
| Author bars beside a note (agent/you runs) | `pad/thread.rs:1037-1095` (`visible_byte_range` 1042, bounds 1055-1056) | `visible_range()` (`editor.rs:374`, block-granular: clamp as today) + `bounds_for_offset` | `threads.rs::a_thread_about_a_passage_answers_into_its_note` |
| Card height = `display_row_count() + CARD_ROOM` rows, `line_height()` | `pad/thread.rs:900-906` | `content_height()` (`editor.rs:364`, pixels: estimated off-screen, measured on screen) + `CARD_ROOM × line_height`. Must be exact on the frame the text changes (patch row 9's reason) — **verify** cards render after layout; else add `laid_out_height()` | `threads.rs::the_card_grows_as_you_write_and_keeps_room_under_the_caret` |
| Pull-to-refresh only from the top: `scroll_offset().y >= 0` | `pad/gestures.rs:277` | `at_top()` (`editor.rs:359`) | `touch.rs::pulling_the_page_down_from_its_top_opens_the_picker`, `::a_page_scrolled_down_scrolls_and_its_momentum_opens_nothing` |

### 1.7 Threads: anchors, marks, cards

| Today | Where | New editor | Tests |
|---|---|---|---|
| Thread places mapped through each edit (`map_page_threads`, `map_answer_place`, `thread::map_place`) | `pad/thread.rs:257, 774`; `P/thread.rs:189` | unchanged host logic, fed per op from `Changed` (`iter_sequential`); `refind` (`P/thread.rs:226`) still heals | `threads.rs` (all 11), `devices.rs::where_a_thread_sits_is_kept_as_soon_as_the_phones_writing_lands` |
| Thread marks: `create_decorations_collection(TextDecoration{background: palette.thread})` | `pad/thread.rs:307-329` | `set_host_marks(RangeSet<HostMark{color}>)` (`editor.rs:55, 554`); the editor maps them, but pile already maps places itself, so pile rebuilds the set on each change (as `refresh_thread_marks` does) | `threads.rs::a_thread_sits_on_its_text...` |
| Quote marks: pile's `Meta` text faded (`TextDecoration` with `color: muted`, `fade_out: 0.45`) | `pad/thread.rs:950-980` | **`HostMark` has only `color` (a background)**: add a text colour (§2.6) | `threads.rs::a_thread_about_a_passage_answers_into_its_note` |
| ⌘⌫ in the card deletes the thread; Esc closes it | `pad/thread.rs:787` (`card_key`, intercepted) | unchanged | `threads.rs::command_backspace_in_the_card_deletes_the_thread`, `::in_vim_esc_leaves_insert_then_closes_the_card` |

### 1.8 Context menu, links, paste and drop

| Today | Where | New editor | Tests |
|---|---|---|---|
| Right click: `on_context_menu(cb)` → `open_context_menu(position)` (not in cards) | `pad.rs:470-481`, `pad/context.rs:90` | `EditorEvent::SecondaryClick{position, pos}` (`editor.rs:48, 1081`) | `context_menu.rs` (all 4) |
| Menu items use `selected_range`, `cursor`, `value`, `marks`, and dispatch gpui-base `Copy/Cut/Paste` | `pad/context.rs:11, 28-78, 110-122` | `selection()`, `state().syntax()`; dispatch `markdown_editor::{Copy,Cut,Paste}` or call `selected_text()`/`paste()` directly | `context_menu.rs::the_keys_move_through_the_menu_and_choose` |
| ⌘-click / ⌘⇧-click follows a link: pile's `on_mouse_down` defers `follow_link(new_window)`, which reads the link **at the caret** | `pad.rs:2997-3013`, `pad/link_menu.rs:330-370` | `EditorEvent::LinkClicked{url, new_window}` (`editor.rs:50, 987`); the caret no longer moves, so `follow` needs a `follow_target(url)` entry beside the caret one (gd keeps the caret one) | `links.rs::command_click_follows_markdown_wiki_and_day_links`, `::command_shift_click_and_gd_capital_open_the_link_in_a_new_window` |
| Image paste: `capture_action(Paste)` → `paste_images` (or tag `Paste`) | `pad.rs:2814-2820, 1712-1798` | capture `markdown_editor::Paste` on the pad's element (actions are GPUI actions in context `MarkdownEditor`, `ED/keymap.rs:8, 95`; capture phase runs before the element's `on_action`, `ED/element.rs:267`). **verify** capture reaches before the editor's handler; inserting the `![[…]]` lines: `dispatch` with `Input(Paste)` | `flows.rs::a_pasted_screenshot_is_kept_in_the_pile_and_shown` |
| File drop on the page | `pad.rs:2994-2996, 1680` | unchanged (pile's `on_drop`), insert via `dispatch` `Input(Drop)` | `flows.rs::copied_files_and_old_embeds_find_their_images` |

### 1.9 Style: text size, light/dark, caret

| Today | Where | New editor | Tests |
|---|---|---|---|
| `Style::apply_to(editor)`: `set_editor_style(editor())`, `set_cursor_blink`, `set_cursor_width`; highlight roles → `HighlightStyle` | `style.rs:216-330` | one `Style::markdown_editor() -> EditorStyle` mapping palette + type scale (`ED/style.rs:45-130` fields); `set_style` | `text_size.rs::text_size_steps_through_the_sizes_and_is_kept_after_a_relaunch` |
| Appearance follows the window; `observe_global::<Style>` re-applies | `pad.rs:425-440` | same observer, `set_style` (relayouts once, `editor.rs:517`) | **none** for dark (add a flow: appearance flip changes `editor.style().background`) |
| ⌘= ⌘- ⌘0 are pile's (text size) | `lib.rs:171-174` | conflict with pile-editor's heading keys (`e3/interaction.md` §7.4): pile's bindings in the editor context must come later (GPUI: later binding wins at equal depth) or pile-editor drops them | `text_size.rs`, `menus.rs::keyboard_shortcuts_lists_the_keys_the_keymap_has` |
| ⌘[ ⌘] history, ⌘L AskAbout, ⌘↩ SendQuestion bound in context `"Input"` (`EDITOR`, `lib.rs:113`) | `lib.rs:124-166` | re-bind in `pile_editor::keymap::CONTEXT` (`"MarkdownEditor"`); drop Enter/Tab/⇧Tab pile bindings | `menus.rs`, `threads.rs::the_next_question_sends_the_note...`, `open.rs::a_note_in_the_pile_opens_in_place_and_back_returns_to_today` |
| Edit menu items are gpui-base actions (`editor::Undo/Cut/Copy/SelectAll`, `lib.rs:270-277`) | `lib.rs:268-280` | keep them (⌘P and settings fields still need them) and have `Pad` `on_action` forward each to the page editor (`undo`/`selected_text`/`paste`/`select_all`) when it's focused; pile-editor can't depend on gpui-kit | `menus.rs::menu_items_reach_the_page_and_its_editor` |
| Steady caret, thin/wide tokens | `style.rs` caret | `CaretStyle{width, blink: None}` | `flows.rs` block caret flow |

### 1.10 Private mode (D25, built ahead)

| Today | Where | New editor | Tests |
|---|---|---|---|
| `DisplayTransform` global (`Rc<dyn Fn(&str)->String>`) read by gpui-base where it shapes a line | `P/private.rs:21, 34-55`; patch row 12 | **missing** in pile-editor (§2.5). Note the page font is now proportional: byte offsets still map 1:1, wrapping follows the made-up text | `private.rs::private_mode_changes_what_is_shown_and_never_what_is_written` (reads the global at `T/private.rs:64`: port to asking the editor what a line shows) |
| Sidebar, ⌘P rows, link menu labels via `private::shown` | `sidebar.rs:515-574`, `link_menu.rs:436-443`, `quick_open.rs:1172-1241` | unchanged (not the editor). The ⌘P **input** is still a gpui-base `InputState` that the `DisplayTransform` patch disguises: **the patch stays** | same |

### 1.11 iPhone (pile-ios) and touch

| Today | Where | New editor | Tests |
|---|---|---|---|
| pile-ios runs `pile::windows::open_main` with `touch::enable` | `pile-ios/src/lib.rs:76-97` | no pile-ios code changes; the switch arrives through `Pad` | iOS `PileUITests.swift` (all) |
| Tap → keyboard (gpui-base patch row 10, `request_virtual_keyboard` on touch press) | patch | pile-editor's own touch input (E4); **verify** it calls `request_virtual_keyboard` (the demo's UI test `testTypingReachesTheEditorThroughTheMirror` passes, `PileUITests.swift:179`) | `testTappingThePageBringsUpTheKeyboardAndTypes` (`:23`) |
| Return continues a list (mobile patch: Return → `enter` key) | vendor gpui-mobile | `structure::enter` via the editor's `enter` binding | `testReturnContinuesAList` (`:35`), `testReturnContinuesAListInTheEditor` (`:191`) |
| Touch selection, handles, edit menu | gpui-base on iOS (minimal) | `ED/touch.rs` (`touch_selection` 196, `touch_menu` 224, `touch_menu_action` 236, edge drags 367-403); pile must **draw the touch menu** as `editor_demo.rs` does | `testLongPressSelectsTheWord` (`:201`), `testDraggingTheEndHandleExtendsTheSelection` (`:210`), today only on the demo: retarget at pile |
| Panel swipe, pull-to-picker, scrim | `pad/gestures.rs` (438 lines) | unchanged, except `at_top()` (§1.6) | `touch.rs` (7 flows), `testSwipingFromTheLeftEdgeBringsOutThePanel`, `testPullingDownFromTheTopBringsUpThePickerWithTheKeyboard` |
| `PILE_EDITOR_DEMO` | `pile-ios/src/lib.rs:15-41`, `editor_demo.rs` | delete after the switch, once its 4 UI tests run on pile | — |

### 1.12 VoiceOver, notices

| Today | Where | New editor | Tests |
|---|---|---|---|
| VoiceOver: **nothing about the page**. Baseline read from the code (E5 wave 1): gpui-base's `Editor` element, which the page renders, never goes through `InputBase` (only `number_input.rs` does), so the `Role::TextInput` at `vendor/gpui-base/src/input/base/mod.rs:236` is not applied; `EditorState`'s render and pile set no `.role(`/`aria_label`; GPUI makes accessibility nodes only for elements with a role. VoiceOver gets the window node (labelled with its title) and nothing for the text, caret or selection | vendor | pile-editor's element sets **no role** (`ED/element.rs`: no `.role(`). Minimum for parity: nothing (today exposes nothing); §2.9's `.role(Role::MultilineTextInput)` + label is a gain; E8 adds runs | **none, and none possible headless**: GPUI's test window (`gpui-pre` 0.3.9 `platform/test/window.rs`) never calls the `a11y_init` activation callback, so `Window::debug_a11y_tree_json` stays `None` in `cargo test`. Manual check with VoiceOver on a fixture |
| Notices (`say`/`hush`, hushed by typing) | `pad.rs:655-700` | unchanged; "typing" = `Changed` with `!origin.remote` | `notices.rs` (3) |

## 2. What to add to pile-editor / pile-markdown (missing APIs)

1. **History group** (Vim Insert, `u` takes back `o`+typing as one): `MarkdownEditor::begin_history_group()` /
   `end_history_group()`. While open, every recorded user transaction joins the group regardless of time or
   `Isolate` (except an undo/redo, which ends it, as the gpui-base patch does); `apply_external` keeps mapping it. In
   pile-markdown's `history.rs`: a `held: bool` on the history state consulted where a new event decides to join.
   Test: port `elsewhere.rs::vim_u_takes_back_the_insert_session_and_leaves_the_agents_text` as an ED test.
2. **`undo(cx)` / `redo(cx)`** on `MarkdownEditor`: wrap `PM/history.rs:404/411` (`undo(state)`/`redo(state)`) in
   `apply`, ending any composition first; the keymap's `EditCommand::Undo` path (`editor.rs:1093`) calls them.
3. **`EditorEvent::ParserFault(ParserFault)`**: `Syntax::fault()` exists (`PM/syntax/mod.rs:593`), catch_unwind runs
   in ingest (`:396-405`), but the editor never reports it. Emit when a transaction or `SyntaxParsed` brings a syntax
   with a new fault; pile writes `.pile/faults/<time>.md` (D23 layer 4).
4. **Unstyled mode**: `ViewConfig::styled: bool` (or `Config::parse: bool`): when false, the state keeps
   `Syntax::unparsed` (`PM/syntax/mod.rs:501`) and never starts `parse_in_background` (`editor.rs:657`); layout
   shapes plain paragraphs, nothing hidden. Used for > 10 MB and non-Markdown files.
5. **Display transform** (private mode): `ViewConfig::display: Option<Rc<dyn Fn(&str) -> String>>` applied in
   `layout.rs` to each block's line text **before shaping and after styling runs are computed from the real text**;
   must preserve byte length (assert in debug). Part of the shaping cache key (`layout.rs:342` hashes): changing it
   clears `laid`. Keeps D25's "Not yet: caret's block real" as an option for later. Plus a test accessor
   (`shown_line(block) -> String`) for `T/private.rs`.
6. **`HostMark` text colour**: `HostMark { background: Option<Hsla>, text: Option<Hsla> }` (`editor.rs:55`), applied
   in `style.rs::text_run`; thread marks use background, quote marks text.
7. **Source mode** (E5.3, D18): a `pile_markdown::Config` field (not `ViewConfig`), switched with `set_config`
   like `Config::line_breaks`, which already re-estimates heights (`editor.rs:533-547`). The commands are **not**
   mode-free: `content_start`/`line_prefix` keep the caret out of `- `/`> ` (`PM/commands/mod.rs:38-42`),
   `hidden_line` skips setext underlines and delimiter rows (`mod.rs:46-63`), conceal always hides prefixes
   (`ED/conceal.rs:43-45`, `parse_hidden` `:270`), `HeightOracle::estimate` drops prefix and markers
   (`ED/heights.rs:89-126`), and soft-break joins must be forced off. All of these read the flag. The toggle keeps
   the selection and the top line (Typora rows 12, 13); the D26 fold stays folded. Details: `e5/fold-source.md`.
8. **Frontmatter fold + protection** (D26): see E5Fold's study.
9. **Accessibility minimum**: element role + label (§1.12).
10. **Card height on the frame the text changes**: confirm `content_height()` reflects this frame's layout for
    on-screen blocks; if layout runs in prepaint after the host reads it, add `rows_height()` measured on demand.

Not missing (looked for and found): `marked_range`, `at_top`, `visible_rows`, `visible_range`, `bounds_for_offset`,
`SecondaryClick`, `LinkClicked`, `Blurred`, `Scrolled`, `CaretShape::Block`, `read_only`, touch API, `paste`,
`selected_text`.

## 3. Offsets: body vs whole file (the riskiest port)

Today every offset pile keeps is a **body** offset for pile pages: carets in `carets` (`pad.rs:852`), thread places
(saved in `.pile/` thread meta, healed by `refind`), ages (`ages.skip(frontmatter)`, `doc.rs:97`; `ages.rs:139`),
`go_to_line` (`doc.rs:642`), merge `body_ops` (`doc.rs:499`), and tests asserting `pad.caret`, `selected_range()`
against body text (`T/devices.rs:109`, `T/elsewhere.rs:78`, `T/context_menu.rs:66`, `T/threads.rs:574-618`). With the
whole file in the editor (D26):

- `Pad::body(cx)` keeps returning the text after pile's frontmatter and `Pad::caret` a body offset, so flow helpers
  stay the same; add `Pad::text` for the whole file. Ages and merge ops become whole-file (delete the skip and
  `body_ops`).
- Thread places: convert on load/save (+/− frontmatter length) so stored meta stays body-relative and needs no
  migration; `refind` covers any miss.
- Tests touching `editor()` directly (14 sites in 7 files: `context_menu.rs:66`, `devices.rs:109,116`,
  `elsewhere.rs:78,329`, `flows.rs:771`, `links.rs:172`, `threads.rs:110,312,567,596`, `touch.rs:148,155,164`) port
  to the new names (`selection()`, `bounds()`, `bounds_for_offset`, `scroll_top()`); prefer `Pad` accessors so the
  next change doesn't touch them again.

## 4. vendor/gpui-base patches after the switch

`vendor/README.md` rows, by who still needs them once the page is pile-editor (remaining gpui-base users:
`quick_open.rs`, `settings_page.rs`, `agent.rs` single-line inputs; gpui-base `TextView` for answers):

| Patch | After the switch |
|---|---|
| `set_cursor_blink`, `set_cursor_width` | **delete** (only `style.rs:220-222`, `pad.rs:2316-2317`); single-line inputs blink as gpui-base does by default [INFERENCE: check the ⌘P caret is acceptable blinking, or keep for consistency] |
| `set_value` forgets the old layout | **delete** (long-note caret bug; single-line inputs unaffected) |
| `begin_undo_group`/`end_undo_group` | **delete** |
| `WrappingIndent::Markdown` | **delete** (+ `T/indent.rs::a_wrapped_list_item_hangs_under_its_text` moves to an ED layout test) |
| Indent guides (`indent_guide_depths`) | **delete** (+ `T/indent.rs::guides_stop_where_the_indented_block_ends`). pile-editor draws no indent guides: a visible change to decide (hidden markers + block indent replace them) |
| `insert_from_elsewhere` / `delete_from_elsewhere` (`UndoManager::map_insert/map_delete`) | **delete** |
| `display_row_count`, `visible_byte_range`, `range_to_bounds` `None` above the view | **delete** |
| Touch press → `request_virtual_keyboard` | **keep** (settings and ⌘P fields on iOS) |
| `scroll_to_offset` | **delete** |
| `DisplayTransform` | **keep** while the ⌘P input is a gpui-base input and private mode must disguise it (D25); delete only if the ⌘P input moves off gpui-base |
| gpui-pre-macos `discardMarkedText`; gpui-mobile keyboard, Return, ime_mirror, clipboard, keychain | **keep** (platform, used by pile-editor; ime_mirror is already pile-editor-shaped) |

Delete in one commit after Sahil's week on the new editor (PLAN E5 gate), with `git diff` against the pristine
commit to confirm only those hunks go.

## 5. D23 layer 4: `panic = "unwind"`

- Today: `[profile.release] panic = "abort"` (`Cargo.toml:30-34`, LTO fat, codegen-units 1, strip). The profile is
  the workspace's, so **pile-ios changes with it** (16.8 MB app binary, SPIKES iPhone baseline) [INFERENCE: grows by
  a similar share; measure].
- Ingest already has `catch_unwind` (`PM/syntax/mod.rs:30, 396`); under `abort` it is dead code. Flip `unwind` in
  the same commit pile first links pile-markdown (PLAN E5.1), not before.
- Cost in PLAN D23: 11.6 → 13.8 MB (+2.2 MB). No measurement record for that number exists outside PLAN-editor.md
  (searched `docs/`); re-measure at the step with `scripts/bench.sh` (binary size row) on both profiles and record in
  SPIKES. Budget: 20 MB (`bench/budgets.json: binary_mb`); latest Mac 11.8 MB (SPIKES 2026-10-13). pile-editor +
  pile-markdown's own code size is a separate delta: measure abort-with-editor and unwind-with-editor to split the two.
- Also `profile.profiling` inherits release: unwind there too (fine).

## 6. Baselines to compare (E5.5)

From `docs/SPIKES.md` and `crates/pile/benches/frame.rs` (headless; `Pad::today` on a 25 KB styled page, a ~250-event
session, reports `keystroke_frame_p50/p99/worst`, `bench/budgets.json` tripwires):

| Measure | Baseline (today's editor) | Source |
|---|---|---|
| Keystroke → frame, headless, 25 KB | p50 0.7 ms, p99 1.1 ms | SPIKES:53 (2026-10-13) |
| Keystroke → painted, focused, 60 Hz | p99 16.3 ms (journal) / 17.3 (2.4 KB note) / 17.5 (104 KB) | SPIKES:61-63 |
| Launch → typing p50 (p90) | 262 ms (278) journal; 311 (337) 2.4 KB note; 492 (561) 104 KB note | SPIKES:61-63 |
| Idle CPU / footprint | 0.5 % / 39.5–51.9 MB | SPIKES:61-63 |
| 104 KB note open, footprint | 115 MB | SPIKES:82 |
| Binary | 11.8 MB (Mac), 16.8 MB (iOS app) | SPIKES:51, iPhone table |
| iPhone keystroke → painted p99 | 12.2 ms empty / 12.4 ms 661 files | SPIKES iPhone baseline |
| iPhone exec → typing p50 | 113 / 115 ms ("→ page", the editor + page + log, 19 ms) | SPIKES iPhone |
| Edit-log record p99 / save p50 | 78 µs / 11.0 ms | SPIKES:52 |
| Parse tripwires | `parse_keystroke_p99_us` 50, `parse_list_150kb_keystroke_p99_us` 2000, `parse_full_1mb_p99_ms` 9 | budgets.json |

Add to `frame.rs` at the switch: a 1 MB paste (Typora row 103, D21 budget), scroll frames over a long page (row
112), and a record of the log path without the diff (should drop the per-batch whole-body copy). Run before/after on
the same machine, same commit otherwise; launch with `scripts/bench.sh --launch 12` on the journal copy and the
104 KB note (the worst case today, and where full parse cost lands).

## 7. The Typora gate rows, where each lands

| Row | What | Where in the plan |
|---|---|---|
| 12, 13 | source ↔ page keeps selection and top line | §2.7, step 9 |
| 14 | same Enter/Backspace/Tab in source mode | §2.7 (the commands read the source flag, so Enter/Backspace/Tab need a per-mode check); flow `lists_continue_and_end_themselves` run in both modes |
| 46 | move paragraph/item, ⌥↑/⌥↓ clash | key-conflict decision (§1.9); `move_paragraph_*` exist (`PM/commands/mod.rs:303-311`) as motion, not move-block: needs a command once decided |
| 56 | multi-line paste into an item | decision first (`commands::inline::paste`, `PM/commands/inline.rs:534`) |
| 68 | paste into a cell, switch pages, bytes saved | flush must take the batch's `Changed` before `load` (`pad.rs:850-856` calls `close_doc`, which flushes): add a flow |
| 102 | control / zero-width chars in a paste | decision first |
| 103 | 1 MB paste in budget | frame.rs addition (§6) |
| 112 | scroll-frame budget | frame.rs addition (§6) |
| 121 | BOM and CRLF round-trip | pile-core keeps bytes (`String`); pile-markdown handles BOM in frontmatter (`PM/syntax/frontmatter.rs`); add a flow: open, edit, save, compare bytes outside the edit |
| 127 | two windows on one page | pile today refuses: one page, one window (`windows.rs:121-170`, `Held::Shown` brings it forward). Either keep that (gate satisfied by policy, record it) or share one state across windows with `apply_external` both ways: a decision for Main/Sahil |

## 8. Build plan (each step keeps `cargo test -p pile` green)

Ordered smallest-safe; **[S]** = can run as a parallel slice (disjoint files listed).

1. **[S-a] pile-editor additions, no pile change** (`ED/editor.rs`, `ED/style.rs`, `ED/layout.rs`, `ED/element.rs`,
   `PM/history.rs`, ED/PM tests): §2.1 group, §2.2 undo/redo, §2.3 `ParserFault`, §2.4 unstyled, §2.5 display
   transform, §2.6 `HostMark` text, §2.9 role. Each with its ED test. Split further if wanted: (2.1+2.2 in
   `PM/history.rs` + `editor.rs` undo bits) vs (2.4+2.5+2.6 in `layout.rs`/`style.rs`) vs (2.3+2.9 in `editor.rs`
   events / `element.rs`) — they meet only in `editor.rs`, so one owner merges.
2. **[S-b] D26 fold** (E5Fold's slice; `ED/conceal*`, `ED/heights.rs`, PM commands for protection). Disjoint from
   S-a except `editor.rs`: coordinate.
3. **[S-c] pile-core op path, no editor change** (`pile-core/src/{writer,doc,log}.rs`): `Writer::apply(ops, src, t0)`,
   `Doc::apply`, `DocLog::record_ops`, beside the old `update`; unit tests that `apply(diff(a,b))` ≡ `update(b)`.
   pile still calls `update`: suite unaffected.
4. **[S-d] pile style mapping** (`P/style.rs` only): `Style::markdown_editor() -> EditorStyle`, unused yet; unit
   test that light/dark/each text size map.
5. **[S-e] tests use Pad accessors** (`T/*.rs` 14 sites, `P/pad.rs` accessor additions only): `Pad::selection`,
   `Pad::caret_bounds`, `Pad::view_bounds`, `Pad::scroll_top` over today's editor, so step 6 doesn't touch tests.
   Disjoint from S-a..S-d.
6. **The switch, behind one type** (`P/pad.rs`, `P/pad/*.rs`, `P/lib.rs` bindings, `P/private.rs`,
   `P/Cargo.toml`, `Cargo.toml` profile): `Pad.editor: Entity<MarkdownEditor>`; `Changed`→batch of ChangeSets→
   `Writer::apply`; `apply_external` for agent and merges; overlays on `bounds_for_*`; Vim through `dispatch`/group/
   undo; `SecondaryClick`, `LinkClicked`, `Blurred`, `Scrolled`; image paste capture; Edit-menu forwarding;
   key-context rebinding; private via `ViewConfig::display`; `panic = "unwind"` + ParserFault → `.pile/faults/`.
   Still `Doc` body-only (editor gets the body; frontmatter fold not yet used) so offsets don't move in the same
   step. This is one step because `Pad.editor`'s type changes every call site at once; inside it, split the work by
   file among sub-agents after the type change lands: `pad.rs` core (construction, load, flush, elsewhere) /
   `pad/thread.rs` / `pad/link_menu.rs`+`pad/context.rs`+`pad/highlights.rs`+`pad/picker.rs` / `vim` apply in
   `pad.rs:2139-2306` / `pad/gestures.rs`+touch menu. Gate: whole flow suite, iOS UI tests, bench before/after.
7. **Whole file in the editor** (`pile-core/src/doc.rs`, `P/pad.rs` load/body/caret, `P/pad/thread.rs` place
   conversion): uses step 2's fold; delete `body_ops`, the ages skip; `Pad::body` stays body. Gate: `flows.rs`,
   `devices.rs`, `midnight.rs`, `history.rs`, `threads.rs`.
8. **Delete the old log path** (`Writer::update`, `Doc::update`, `log::diff` if unused elsewhere — `pile-core` tests
   use it) and pile's `on_enter`/`ListItem`/`OnEnter`/`MarkdownHighlighter`, Role→`HighlightStyle` in `style.rs`,
   `paint_block_caret`, `EDITOR_INSET_*`. **[S]** with step 9 (disjoint: pile-core/markdown.rs vs pile-editor).
9. **Source mode** (`ED` §2.7 + `P/lib.rs` View menu item + flow for rows 12-14).
10. **Gate additions**: flows for rows 68, 121, > 10 MB unstyled, dark mode; frame.rs 1 MB paste and scroll;
    VoiceOver note; retarget the 4 editor-demo iOS UI tests at pile and delete `editor_demo.rs`.
11. **After Sahil's week**: delete the vendor patches marked delete in §4 (one commit, `vendor/README.md` rows
    removed), `T/indent.rs`.

Parallel slices summary: steps 1 (S-a, internally 2-3 ways), 2 (S-b), 3 (S-c), 4 (S-d), 5 (S-e) all run at once on
disjoint files (S-a/S-b share only `ED/editor.rs`); step 6 is the serial integration point, fanned out by file once
the field type changes; 8 ∥ 9; 10's flows split by test file.

## 9. Open decisions surfaced

1. Two windows on one page (row 127): keep "one page, one window" or share state.
2. Indent guides: gone with the new layout (hidden markers), or ported.
3. Key conflicts with pile's keymap (⌘0/⌘=/⌘-, ⌘[/⌘], ⌘L, ⌘↩, ⌥↑/⌥↓): `e3/interaction.md` §7.4.
4. Paste rules for rows 56 and 102.
5. Whether `ParserFault` files go in `.pile/faults/` per window or per device (D23 says pile writes them).
