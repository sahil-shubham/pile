# UI placement: Markdown in the context menu, a way to open the sidebar, a simpler file tree

Research for a discussion with Sahil, 2026-10-25. No product code or PLAN changes. Repo citations are
`file:line` as of today (the files are changing, so a line can move). Outside facts were checked today and
link to their source. `[INFERENCE]` marks what I concluded but didn't observe. Of his pile I read only file
names, sizes and mtimes, the paths in `.pile/docs.json`, and three metadata columns of the old activity log
(§3.3), never a page's text. The one probe ran on synthetic files in `/tmp`, since removed.

> "We need to work on UI interactions and placements of markdown elements through the context menu. One
> should be able to open the sidebar through some UI too." … "a file tree which is representative of the
> actual directories with maybe elements which prioritize 'today', 'yesterday', 'this week', 'last week' …
> in general a person doesn't really go to a year ago for it." The same message says "I want users to learn
> markdown through this behaviour", and that goal shapes §1.

## Summary

| Question | Recommendation | First version |
|---|---|---|
| Markdown in the right-click menu | A menu that depends on where you click. The element's own actions come first, then Cut/Copy/Paste, then **rows of Markdown markers**: `¶` `#` `##` `###` `-` `1.` `[ ]` `>` ```` ``` ```` for turning a block into another kind, and `**` `*` `~~` `` ` `` `[]()` for inline formats. The markers themselves are what's offered, so the menu teaches the syntax. No submenus. | Mac: selection, heading, list/task, table, link, image, empty line. A **Format** menu in the menu bar carries everything with its keys. |
| iPhone | A row pile draws above the keyboard: Aa · list · task · ⇤ ⇥ · link · hide keyboard. It's the only way to indent on a phone today. | The bar, plus Highlight in the edit menu. |
| Slash command | Judged and not recommended now. It hides the syntax Sahil wants people to learn, and on the iPhone `/` is behind the 123 key. | — |
| Opening the sidebar | A quiet sidebar button in the title bar, right of the window buttons. The title bar exists on the iPhone too, so the same button goes there, beside the swipe. View → Show/Hide Sidebar. | Button on both, a tooltip with ⌘⇧L, an iPhone UI test. |
| File tree | Optional **Recent + Folders** layout. Today, Yesterday, This week and Last week sit on top: day pages by their date, with their stems under them, and other pages by when they last changed. The real folders stay below. Day files read "Sun 25 Oct". | Groups by calendar week, Earlier folded, set from View and Settings. Pinned and a calendar come later. |

## 1. Markdown elements through the context menu

### 1.1 What pile has today

- **Right-click (Mac).** `Pad::context_items` (`crates/pile/src/pad/context.rs:29-87`) builds a flat list:
  - on a link: Open Link, Open Link in New Window, Copy Address (`:38-49`);
  - Cut, Copy, Paste, greyed out where they don't apply (`:51-53`);
  - Reset Column Widths, only in a resized table (`:55-62`);
  - the highlight colours as one row of dots, plus "remove" when there's a highlight (`:64-76`; `Item::Colours` in `crates/pile/src/context_menu.rs:19-20`);
  - Ask About Selection (`:78-81`);
  - Page History… (`:82-85`).
  Items are `Action`, `Colours` and `Separator` (`context_menu.rs:13-22`). There are **no submenus**.
- **Keys in the menu.** Each row's key comes from the live keymap (`context.rs:175-189`) and is drawn right-aligned and muted (`:214-219`). ↑↓ move between rows, ←→ along the dots (`context_menu.rs:4-6`).
- **Highlight colours.** Nine are read; five are offered: Yellow, Green, Blue, Pink, Purple (`crates/pile/src/highlight.rs`, `Colour::OFFERED`). Edit → Highlight holds the same five (`crates/pile/src/lib.rs:438,474-488`).
- **`link_menu.rs` is not a context menu.** It's the `[[` suggestion list (`crates/pile/src/pad/link_menu.rs:1-12`). Its machinery (a list anchored at the caret and opened by typing) is what a slash menu would reuse.
- **The menu bar** is pile, File, Edit, Go, View, Help (`lib.rs:405-471`). There's **no Format menu**.
- **iPhone.** The edit menu is pile's own dark pill: Cut, Copy, Paste, Select All (`crates/pile/src/pad.rs:2850-2911`, `pile_editor::TouchMenuItem`). There's no right-click equivalent, nothing for highlight, links or tables, and no bar above the keyboard. Nothing in `crates/pile-ios` uses UIMenu, UIEditMenuInteraction or inputAccessoryView. GPUI's view ends at the keyboard's top (`crates/pile-ios/ios/main.m:51-59`), so a row pile draws at the bottom of its view sits directly on the keyboard.
- **Indenting on the iPhone.** grep finds no indent or outdent on touch (`pile-editor/src/touch.rs`, `pad/gestures.rs`, `pile-ios`), and the iOS keyboard has no Tab key. Nesting a list on the phone is therefore impossible today `[INFERENCE from code; not tried on the device]`.

### 1.2 What the editor can do: commands a menu could reach

All commands are in `crates/pile-editor/src/keymap.rs:186-224` (`editor_actions!`), with keys in `key_bindings()`. The app reaches only Cut, Copy, Paste, Undo, Redo, Select All, Highlight and Reset Column Widths from a menu. Everything else is key only, or has no way in at all.

| Element | Command (action → function) | Key today | Reachable |
|---|---|---|---|
| Bold · italic · inline code · strike | `Strong`, `Emphasis`, `InlineCode`, `Strike` → `inline::toggle` (`keymap.rs:192-195`; markers `**` `*` `` ` `` `~~`, `pile-markdown/src/commands/inline.rs:144-150`) | ⌘B ⌘I ⌃\` ⌃~ | key |
| Link | `Hyperlink` → `inline::link`: a selection becomes `[sel](clipboard)` (`keymap.rs:196`) | ⌘K | key |
| Highlight | `inline::highlight(state, Option<Colour>)`, through `HighlightYellow…`/`RemoveHighlight` (`lib.rs:491-500`) | none (⇧⌘H is Page History, `lib.rs:189`) | menus |
| Heading level | `Paragraph`, `Heading1-6` → `inline::set_heading`; choosing the current level goes back to a paragraph (`keymap.rs:197-203`) | ⌘1–⌘6; ⌘0 **taken by Actual Size** (`lib.rs:196-197`) | key |
| Heading ± | `Increase/DecreaseHeadingLevel` (`keymap.rs:204-205`) | ⌘= ⌘- **taken by Bigger/Smaller** (`lib.rs:191-195`) | **none** |
| Indent / outdent | `Indent`, `Outdent` → `structure::indent/outdent` (`keymap.rs:206-207`) | Tab ⇧Tab; ⌘] ⌘[ **taken by Back/Forward** (`lib.rs:183-186`) | key (Mac only) |
| Task | `ToggleTaskStatus` → `structure::toggle_task` (`keymap.rs:219`); clicking the box | ⌃X | key, click |
| Table | `InsertTable` (3×4), `AddRowBelow`, `DeleteRow`, `MoveRowUp/Down`, `MoveColumnLeft/Right`, `ResetColumnWidths` (`keymap.rs:208-218`) | ⌥⌘T ⌘↩ ⇧⌘⌫ ⌃⌘↑↓←→ | key; reset by menu |
| Table, no action yet | `table::insert_row_above`, `insert_column(after)`, `delete_column`, `align_column` (`pile-markdown/src/commands/table.rs:416,501,550,621`) | — | tests only |
| Paste as plain text | `PasteAsPlainText` (`keymap.rs:187`) | ⇧⌘V | key, not in Edit |
| Image | No command. ⌘V or a drop copies the image in (`pad.rs` `insert_images`). The editor knows where a figure is drawn (`pile-editor/src/layout.rs:1246` `figure_at`). | — | paste or drop |
| **Not built** | Quote, bullet, numbered and task list, code fence, rule, insert image: Typora's ⌥⌘Q ⌥⌘U ⌥⌘O ⌥⌘X ⌥⌘C ⌥⌘- ⌃⌘I are asserted unbound (`pile-editor/src/keymap/tests.rs:88-109`). The reason: "no rule written down to build from" (`keymap.rs:22-24`). Typing already builds them (`structure::enter`). | — | typing only |

Two plans disagree on keys. `PLAN-v0-core-flows.md:201-203` says "No formatting shortcuts… (⌘B/⌘I/⌘↩ were built and removed, 2026-10-09)". `PLAN-editor.md:516` brings Typora's Markdown keys back as host-rebindable commands, and `keymap.rs` binds them. A Format menu settles this in favour of keys, so the core-flows line needs updating once Sahil decides.

### 1.3 What other apps do

- **Typora.** It has **Paragraph** and **Format** menus with keys. Paragraph: ⌘1–6, ⌘0 Paragraph, ⌘= ⌘- level, ⌥⌘T table, ⌥⌘C code fences, ⌥⌘Q quote, ⌥⌘O / ⌥⌘U lists. Format: ⌘B ⌘I ⌘U, ⌃⇧\` strike, ⌘K link, ⌃⌘I image ([Shortcut Keys](https://support.typora.io/Shortcut-Keys/)). On the Mac Typora has no zoom keys, which is why ⌘0 and ⌘= are free there. The menu strings also include Task List, Horizontal Line, Highlight, Clear Format ([Menu.strings](https://raw.githubusercontent.com/typora/Typora-i18n/master/ko-KR.lproj/Menu.strings)).
  - The **right-click** menu gained a styles section on macOS in 1.14 ("context menu for setting styles", [What's New 1.14](https://support.typora.io/What's-New-1.14/)).
  - In a table, it adds Add Row Above/Below, Delete Row, Add Column Before/After, Delete Column, Copy/Delete Table (the Menu.strings "Extra Context Menu" group). Alignment is in a toolbar above the table, not in the menu ([Table Editing](https://support.typora.io/Table-Editing/); also `docs/research/typora/hands.md:122,170`).
  - On an image: Delete Image, which **deletes the file on disk**, and Move/Copy Image to ([Images](https://support.typora.io/Images/)).
  - The floating toolbar (1.14) is off by default (`docs/research/typora/releases.md:89`).
- **Obsidian.** The editor menu has **Insert → Table**. Right-clicking a table adds, deletes, moves, sorts and aligns rows and columns ([Advanced formatting syntax](https://raw.githubusercontent.com/obsidianmd/obsidian-help/master/en/Editing%20and%20formatting/Advanced%20formatting%20syntax.md)). The full Format/Paragraph submenus are not in the help `[UNCONFIRMED]`.
- **Notion.** A hover `+` and a `⋮⋮` handle sit in the left margin. The handle drags a block and opens Turn into, Color, Duplicate, Move to, Delete. `/` opens both menus, and "your most used and recently used blocks" are at the top ([Writing and editing basics](https://www.notion.com/help/writing-and-editing-basics)).
- **Apple Notes (Mac).** One Format menu with keys ([shortcuts](https://support.apple.com/guide/notes/keyboard-shortcuts-and-gestures-apd46c25187e/mac)):
  - text styles: Title ⇧⌘T, Heading ⇧⌘H, Subheading ⇧⌘J, Body ⇧⌘B, Monostyled ⇧⌘M;
  - lists: bulleted ⇧⌘7, dashed ⇧⌘8, numbered ⇧⌘9, checklist ⇧⌘L;
  - Block Quote ⌘', table ⌥⌘T.
  The **Aa** toolbar button opens the same styles ([Format text](https://support.apple.com/en-in/guide/notes/apd1955d3b21/mac)). On the **iPhone**, a strip above the keyboard holds Aa (styles, highlight), checklist, table and attachments. Touching and holding Aa gives a quick list ([Apple 118442](https://support.apple.com/en-us/118442)).
- **Bear 2.** A formatting bar on the Mac and a formatting keyboard on the iPhone. It holds headings, todos, lists, bold, italics, highlighter, links and tables. Long press shows more (H1–H4). Keys: ⌘1–6, ⌘L bullets, ⇧⌘L numbered, ⌘T todo, ⇧⌘T quote ([Markdown in Bear](https://bear.app/faq/how-to-use-markdown-in-bear)).
- **Apple HIG, [context menus](https://developer.apple.com/design/human-interface-guidelines/context-menus):**
  - "Aim for a small number of menu items"; about three groups at most; submenus one level deep.
  - "Hide unavailable menu items, don't dim them."
  - "Always make context menu items available in the main interface, too."
  - "Show keyboard shortcuts in your app's main menus, not in context menus."
- **Apple HIG, [edit menus](https://developer.apple.com/design/human-interface-guidelines/edit-menus):** custom formatting goes "after the system-provided commands in the format section"; "avoid implementing other controls that perform the same functions as edit menu items".

### 1.4 Options judged

| Option | For | Against | Verdict |
|---|---|---|---|
| **A. Typora's menus:** Cut/Copy/Paste, then Paragraph ▸ Format ▸ Insert ▸ everywhere | Complete and familiar. A Typora user finds everything in one place. | Needs submenus, a new `Item` kind with its own navigation. Long and the same everywhere, against HIG's "prioritize relevancy". Hides the syntax behind words ("Unordered List"). | Use its **vocabulary and keys**, not its shape |
| **B. Depends on the click, with marker rows (recommended):** the element's actions first, then the clipboard, then one row of block markers and one of inline markers, Highlight dots, Ask | Short, and different where it matters. The **markers are the buttons**, so the menu teaches Markdown, Sahil's stated goal. Reuses the dots row (`Item::Colours`'s ←→ stops), so no submenus. | A row of glyphs is less self-explanatory than words. It needs a hint line and tooltips (below). More cases to build and test. | **Recommend** |
| **C. Notion handles** (`⋮⋮` in the margin on hover) | Easy to find with a mouse; dragging moves a block. | Puts chrome in the margin where pile now hangs heading markers (commit 6a061ea). pile edits text, not blocks. "Chrome appears only when asked for" (`PLAN-v0-core-flows.md:125-126`). | Not now; moving blocks is ⌥↑↓ / ⌃⌘↑↓ |
| **D. A toolbar that floats over the selection** | Discoverable. | Appears without being asked. Threads tried "a card appearing as you move reads as noise" (`PLAN-threads.md:116`). Typora ships its own toolbar off by default. | Not by default; at most an opt-in later |
| **E. Slash command** (`/` on an empty line or at a line's start opens a list like `[[`) | Keyboard-fast. Reuses `link_menu`'s list. Could insert the literal Markdown (`/quote` → `> `) and show it. | Hides syntax behind names, so you learn `/quote`, not `>`. `/` starts paths and dates in prose. On the iPhone `/` is on the 123 layer, which costs more than typing `- `. The agent may claim `/name` for skills (`docs/archive/PLAN-skills-and-reminders.md:25`). | Not now. The bare-marker typing (a space commits `#`, `-`, `>`, `1.`) already is pile's slash command, and it teaches. |
| **F. Menu bar only** (a Format menu, no right-click additions) | Cheapest, and HIG-complete. | Sahil asked for the context menu, and on the iPhone there is no menu bar. | Part of B, not instead of it |

### 1.5 Design: the menu, case by case

The block row holds the markers as typed: `¶` (paragraph), `#` `##` `###`, `-`, `1.`, `[ ]`, `>`, ```` ``` ````. The caret's current kind is drawn in ink, the rest muted. When a marker is picked (pointer or ←→), the row's hint shows its name and key, so words and keys stay one glance away. The inline row works the same way with `**` `*` `~~` `` ` `` `[]()`. Choosing the current kind again turns the block back into a paragraph, as ⌘1–6 already do (`inline.rs:431`).

On a word, no selection, in a paragraph:

```
┌──────────────────────────────────────────┐
│ Cut                                   ⌘X │   hidden when nothing is selected?  (decision 3)
│ Copy                                  ⌘C │
│ Paste                                 ⌘V │
├──────────────────────────────────────────┤
│ ¶  #  ##  ###  -  1.  [ ]  >  ```        │   ← block row: turns this line into…
│ Heading 2                             ⌘2 │   ← hint for the picked stop
├──────────────────────────────────────────┤
│ Page History…                        ⇧⌘H │
└──────────────────────────────────────────┘
```

On a selection (inline formats and highlight come before the block row):

```
┌──────────────────────────────────────────┐
│ Cut  ·  Copy  ·  Paste       (as today)  │
├──────────────────────────────────────────┤
│ **   *   ~~   `   []()                   │   inline row; picked: "Bold  ⌘B"
│ ●  ●  ●  ●  ●  ⌫          (highlight)    │   existing dots row
├──────────────────────────────────────────┤
│ Ask About Selection                   ⌘L │
└──────────────────────────────────────────┘
```

In a list item or task (the element's group goes first, the way a link's does today):

```
│ Check                                 ⌃X │   only on a task: Check / Uncheck
│ Indent                                 ⇥ │
│ Outdent                               ⇧⇥ │
├──────────────────────────────────────────┤
│ Cut · Copy · Paste                       │
├──────────────────────────────────────────┤
│ ¶  #  ##  ###  [-]  1.  [ ]  >  ```      │   current kind ( - ) inked
```

In a table cell (the commands exist; four need actions):

```
│ Add Row Above                            │   needs an action (table.rs:416)
│ Add Row Below                         ⌘↩ │
│ Delete Row                           ⇧⌘⌫ │
│ Add Column Before · After                │   needs actions (table.rs:501)
│ Delete Column                            │   needs an action (table.rs:550)
│ Align   ⟸  ≡  ⟹                         │   a 3-stop row; needs an action (table.rs:621)
│ Reset Column Widths                      │   only when resized (as today)
├──────────────────────────────────────────┤
│ Cut · Copy · Paste                       │
```

On an image (hit-tested with `figure_at`):

```
│ Open Image                               │   the zoomable viewer from the same feedback
│ Copy Image                               │
│ Reveal in Finder                         │
├──────────────────────────────────────────┤
│ Cut · Copy · Paste                       │
│ Remove Image                             │   deletes the ![]() text only; the file stays
```

Typora's Delete Image also deletes the file on disk. pile shouldn't: everything else in pile is undoable text, and a file pulled out from under an undo step breaks that `[INFERENCE]`.

- **On a heading** the block row leads, with the level inked. Cut/Copy/Paste follow.
- **On a link** the menu stays as today.
- **In a code block:** Copy Code Block, then the clipboard. There's no block row, because a fence's content isn't Markdown.
- **On an empty line** an Insert group leads: Table ⌥⌘T, Code Block, Rule, Image…. Image… copies the file into `assets/` as a drop does.

The menu has at most three groups, the element's own first, per HIG. Ask About Selection and Page History stay at the bottom as today.

### 1.6 Keys and syntax shown

The HIG says context menus shouldn't show keys. pile's menu already does (`context.rs:175-219`), and Sahil asked for them. I'd keep them because pile draws its own menu, and seeing the key is how you learn it. The marker rows add the syntax, so every choice shows what it types, what it's called and its key. This is a decision for Sahil (decision 2).

### 1.7 Mac menu bar: a Format menu

One **Format** menu between Edit and Go, like Apple Notes'. Typora splits it into Paragraph and Format; one menu is fewer places to look. Help → Keyboard Shortcuts picks it up automatically, because it lists every menu item with a key (`crates/pile/src/shortcuts.rs:105-119`).

```
Format
  Paragraph                       (no key: ⌘0 is Actual Size; ⌘n on the current level already reverts)
  Heading 1 … Heading 6          ⌘1 … ⌘6
  Bigger Heading / Smaller Heading  (no key: ⌘= ⌘- are text size)
  ───
  Bulleted List                  ⌥⌘U
  Numbered List                  ⌥⌘O
  Task List                      ⌥⌘X
  Check / Uncheck                ⌃X
  Quote                          ⌥⌘Q
  Code Block                     ⌥⌘C
  Rule                           ⌥⌘-
  Indent / Outdent               ⇥ / ⇧⇥   (⌘] ⌘[ stay Back/Forward)
  ───
  Bold ⌘B · Italic ⌘I · Strikethrough ⌃~ · Code ⌃` · Link ⌘K
  Highlight ▸  (moved from Edit)
  ───
  Table ▸  Insert Table ⌥⌘T, rows, columns, Move, Align ▸, Reset Column Widths
Edit gains: Paste as Plain Text ⇧⌘V
```

The keys follow Typora, which pile's keymap already follows (`PLAN-editor.md:516`; ⌥⌘X comes from Typora's own key dictionary, `keymap/tests.rs:100`). pile's collisions with Typora are ⌘0, ⌘= and ⌘- (text size) and ⌘[ ⌘] (Back/Forward). I'd keep pile's, which match Apple's apps. Those Format items then go without keys.

### 1.8 iPhone

- **The edit menu.** pile's pill (`pad.rs:2850`) gains **Highlight** on a selection, and **Format ›**, which slides the pill over to `**` `*` `~~` `` ` `` `[]()`. This follows HIG: formatting after the system commands.
- **A bar above the keyboard,** drawn by pile at the bottom of its view, so no UIKit is needed (`main.m:51-59`). It shows only while the keyboard is up. Each button is 44 pt (`touch::ROW`, `crates/pile/src/touch.rs:37`), and each acts on the caret's block.

```
┌─────────────────────────────────────────────┐
│  Aa    -    [ ]    ⇤    ⇥    []()      ⌄    │   44 pt, on the keyboard's top edge
└─────────────────────────────────────────────┘
```

- **Aa** opens a sheet with the block row (`¶` `#` `##` `###` `-` `1.` `[ ]` `>` ```` ``` ````) and the inline row, as Notes' Aa does.
- **`-`** and **`[ ]`** turn the line into a list or a task. Tasks live mostly in day pages: of the 381 files with tasks in his Obsidian vault, 313 were daily notes (`docs/research/notes-corpus.md:26`).
- **⇤ ⇥** are the phone's only way to nest a list.
- **⌄** hides the keyboard.
- The phone has no slash command: `/` is on the 123 layer.

### 1.9 First version

1. **New pile-markdown commands for block kinds.** Paragraph, quote, bullet, numbered, task, code fence and rule each need a pure command: one undo step, nothing outside the block touched. The keymap says the rule isn't written down yet (`keymap.rs:22-24`). So the first step is measuring Typora's ⌥⌘Q/U/O/X/C in the hands harness on single lines, multi-line selections, nested items and existing lists, and writing the rule as was done for tables (`docs/research/typora/hands.md`). Then build.
2. **Actions** for the four test-only table commands, and for Paste as Plain Text in Edit.
3. **`Item::Stops`** generalises `Item::Colours` into a row of stops: each stop has a glyph, an action, a hint and a current flag. The dots become one use of it (`context_menu.rs:13-59`). `context_items` picks the case from `Syntax::block_at` (`pile-markdown/src/syntax/mod.rs:722`), `Table::at` and `figure_at`.
4. **The Format menu** and Edit → Paste as Plain Text in `lib.rs::menus`.
5. **iPhone:** the bar and the pill's Highlight. The Aa sheet can follow.

### 1.10 Test plan

- **Unit.** Each block command on a corpus of cases (single line, selection across kinds, nested list, inside a table or a fence). Check bytes, one undo step, and that the caret stays in place. Follow `pile-markdown/src/commands/tests.rs`.
- **Keymap.** `action_table_covers_every_action_once` and `NOT_BUILT` (`keymap/tests.rs:88,344`). The block keys move out of `NOT_BUILT`. Collision tests confirm ⌘0, ⌘=, ⌘- and ⌘[ ⌘] keep pile's meaning.
- **Menu.** Extend `crates/pile/tests/context_menu.rs` (`a_right_click_opens_what_fits_where_it_landed`, `:127`). Check one menu per context (word, selection, heading, list, task, table, image, link, code block, empty line) through `Item::labels`, ←→ along a marker row, and that choosing ## on a paragraph writes `## `. `tests/menus.rs` checks the Format menu and that Help lists its keys.
- **Headful.** Right-click each element in the real window, as the writing-feel sessions were run. Sahil judges whether the marker rows read clearly.
- **iPhone.** XCUITests in `PileUITests.swift`: the bar appears with the keyboard and goes with it, `-` makes a list item, ⇥ nests it, and Highlight on a selection writes `==`.

## 2. Opening the sidebar through UI

### 2.1 Today

- **Mac.** Three ways in, none visible on the page:
  - **Keys:** ⌘⇧L (`lib.rs:172`), ⌃⌘1/2/3 for Files/Outline/Threads (`lib.rs:173-175`), Vim `Space e`/`Space o` (`crates/pile/src/vim.rs:104-107`);
  - **Menu:** View → "Sidebar" (`lib.rs:454`);
  - **Tabs** inside the open sidebar (`crates/pile/src/sidebar.rs:614-626`).
  The sidebar is 240 px (`crates/pile/src/style.rs:209`). It folds away when the page wouldn't keep `min_page` (`pad.rs:1154-1163`), and is remembered per window in `.pile/windows.json` (`crates/pile/src/windows.rs:330-342`).
- **The title bar** is pile's own: 40 px, window buttons at (16, 14), a centred muted title and a failed-save indicator on the right. It has **no buttons** (`pad.rs:2462-2490`, `style.rs:207-208`). "There's no toolbar or status bar; chrome appears only when asked for" (`PLAN-v0-core-flows.md:125-126`).
- **iPhone.**
  - **Swipe:** a swipe from within 20 pt of the left edge pulls the panel out under the finger (`touch.rs:4-6,25`; `pad/gestures.rs:203-211`), 85% of the width up to 360 pt (`touch.rs:40-42`).
  - **Pull-down** opens the picker.
  - **Settings** is at the panel's bottom because "On a phone there's no menu bar" (`sidebar.rs:646`).
  - **The title bar** is drawn on the phone too (`pad.rs:3034` is unconditional).
  - **Gestures only:** nothing visible opens the panel.

### 2.2 What others do

- **Typora:** the sidebar toggles "from the titlebar on macOS", plus ⌘⇧L ([Quick Start](https://support.typora.io/Quick-Start/)).
- **Obsidian:** a left-expand icon, and the ribbon stays visible while the sidebar is closed. On mobile, a swipe or the icon ([Sidebar](https://raw.githubusercontent.com/obsidianmd/obsidian-help/master/en/User%20interface/Sidebar.md)).
- **Apple Notes:** a sidebar toolbar button, and View → Show Sidebar ⌃⌘S ([shortcuts](https://support.apple.com/guide/notes/keyboard-shortcuts-and-gestures-apd46c25187e/mac)).
- **Bear:** the View menu and swipes. I found no visible button ([Bear FAQ](https://bear.app/faq/hide-the-sidebar-and-note-list-on-mac-and-ipad/)).
- **HIG, [toolbars](https://developer.apple.com/design/human-interface-guidelines/toolbars):** a sidebar toggle sits "at the far leading edge". "Make every toolbar item available as a command in the menu bar."
- **HIG, [sidebars](https://developer.apple.com/design/human-interface-guidelines/sidebars):** "a show/hide button or … Show Sidebar and Hide Sidebar commands", and "Avoid hiding the sidebar by default". pile does hide it by default (`PLAN-v0-core-flows.md:88`), which makes a visible way in more important.

### 2.3 Options judged

| Option | For | Against | Verdict |
|---|---|---|---|
| **A title-bar button**, right of the window buttons, always shown, muted (recommended) | Where every Mac app puts it (HIG, Notes, Typora). One glyph beside the always-visible window buttons adds almost no noise. Same position open or closed. | One more mark on a bare page | **Recommend** |
| The same button, but shown only while the pointer is over the title bar | Zero chrome while writing | A control that isn't there until you know to look is barely discoverable, the very thing Sahil asked to fix | A variant if A feels loud |
| A hover zone at the left edge (Arc style) | No chrome at all | Opens by accident on the way to the window buttons or a left-side Dock, and it can't be discovered | Not recommended |
| Clicking the title (the date) opens the sidebar | A natural target | The title bar drags the window on mouse-down (`pad.rs:2476-2481`). Click versus drag is ambiguous, and nothing says it's clickable. | No |
| A status bar or corner button (Typora on Windows, Obsidian's ribbon) | Discoverable | pile has no status bar on principle | No |
| Menu item only (what exists) | — | Not "some UI" | Keep it, but name it Show/Hide Sidebar (HIG) |
| A trackpad swipe from the left on the Mac (Bear) | Mirrors the phone | Invisible; a bonus at best | Later, optional |
| **iPhone:** a button at the title bar's left (recommended) | Visible, a 44 pt target, same place as on the Mac | Swiping still works; the button just shows it exists | **Recommend** |
| iPhone: a bottom toolbar (Notes) | Thumb-reachable | A permanent bar on a small screen | No |

### 2.4 Design

```
Mac, sidebar closed
┌──────────────────────────────────────────────────────────────────────┐
│ ● ● ●  ▯▏              Sunday, 25 October 2026                      │  40 px
│                                                                      │
│                 page …                                               │

Mac, sidebar open (the button stays put, drawn in ink)
┌──────────────────────────────────────────────────────────────────────┐
│ ● ● ●  ▮▏              Sunday, 25 October 2026                      │
│ Files · Outline ·│                                                   │
│ Threads          │   page …                                          │

iPhone
┌─────────────────────────────┐
│ ▯▏       Sun 25 Oct         │  title bar; ▯▏ = 44 pt target at the left
│                             │
```

- **The glyph** is a 16×13 rounded rectangle with a 1 px pane line, like SF Symbols' `sidebar.left`, drawn with two `div`s so no icon font is needed. Its target is 28×28, centred on the window buttons' row (y = 20) at x ≈ 80–108, clear of the buttons at x = 16 `[INFERENCE: the buttons end near x = 68 at standard metrics; measure in the window]`.
- **States:** muted, ink on hover, ink while the sidebar is open. The tooltip reads "Show Sidebar ⌘⇧L" or "Hide Sidebar ⌘⇧L", so the button teaches its key. Private Mode doesn't change it.
- **A click** runs `ToggleSidebar`, so it does what ⌘⇧L does, including the remembered view.
- **In a window too narrow for the sidebar** (`pad.rs:1154-1163`), the click opens it as an overlay over the page, as on the phone (`gestures.rs:314-375`), instead of doing nothing. This is decision 7.
- **View → "Show Sidebar" / "Hide Sidebar".** The label follows the state, since `set_menus` already rebuilds the menus with state (`lib.rs:394-399`).

### 2.5 First version and tests

- **v1:** the Mac button with its tooltip, the iPhone button, and the menu label.
- **Tests:**
  - `crates/pile/tests/sidebar.rs`: clicking the `sidebar-button` debug selector opens Files, a second click hides it, and the state lands in `windows.json`; in a narrow window the click shows the overlay.
  - XCUITest: tapping the button brings out the panel, next to `testSwipingFromTheLeftEdgeBringsOutThePanel` (`PileUITests.swift:57-64`).
  - Headful: check the glyph's alignment with the window buttons in light, dark and full screen (where the window buttons hide and the glyph moves to x = 16).

## 3. A simpler file tree

### 3.1 What was discussed before

- **2026-10-13 session.** Sahil: "most of what matters is this week / last week / this month / last month kinda ways of semantically finding files, are there ux / human behavioural research into how journals are better organized?" The reply (`~/.omp/agent/sessions/2026-10-12T12-24-54-329Z_01a13012-….jsonl`, the answer after that prompt) proposed a Days layout: Today, Yesterday, This week (weekday names), Last week, Earlier in October, September, then years folded. It used calendar weeks, not rolling windows, showed each day's first line, and used ⌥↑↓ to jump between groups. Sahil put it after the image work ("S3 and this days navigation later"), and it was never written into docs.
- **Research cited then.** Stuff I've Seen: of items reopened, "6.6% … first seen that day, 21.9% within the last week, 45.9% within the last month, and 89.4% during the last year" ([Dumais et al., SIGIR 2003](http://susandumais.com/siscore-sigir2003-final.pdf)). This was mostly email and web pages, so it's a long tail, not a cliff: over half of reopened items were older than a month. The other studies quoted that day (Thompson 1993, Huttenlocher 1990, Wagenaar 1986, Ringel 2003, Teevan 2004) were not re-checked today.
- **What the docs decide** (none of it covers recency):
  - "**Files**: the folder tree, with `days/` newest first" (`PLAN-v0-core-flows.md:88-93`);
  - the sidebar is hidden by default and remembered (`:117`);
  - ⌘P lists day pages as "Thu 8 Oct 2026 · first line…", and recent files (this window's back/forward list) rank higher (`:325-326`);
  - a **Days view** is named but undesigned (`PLAN-stems.md:57-58,117`; `PLAN-roadmap.md`, backlog item 7 "The day is the spine");
  - nothing on pinned notes, a calendar or Today/Yesterday groups.

### 3.2 What the sidebar shows now

- **Files** is a real tree. Folders come first, then files by name (`pile-core/src/files.rs`, test at `:145`). Only `days/` is reversed, newest first (`sidebar.rs:287-290`).
- **Rows are raw names** (`2026-10-25.md`, folders as `days/`, `sidebar.rs:515-522`), with a 12 px indent per level. The current file is drawn in ink and medium weight.
- **Folders containing the current file** open by themselves (`sidebar.rs:171-190`), so on a day page `days/` is open, with **636 rows**.
- **No dates are kept:** `Item` is `{name, path, is_dir}` (`sidebar.rs:84-90, 281-285`), though `files::children` already returns `modified`.
- **Recency exists only in ⌘P** (`by_recency`, `crates/pile/src/quick_open.rs:1673-1679`), from the window's back/forward stacks (`pad.rs:1494-1509`). It isn't persisted.

### 3.3 Sahil's pile, measured (names, sizes and mtimes only)

`~/Pile` → `~/Projects/journal`. Top-level folders: `agent/` (2 files), `assets/` (65), `days/` (636), `notes/` (1), `threads/` (13).

| Measure | Value |
|---|---|
| Day pages | 636 files: 628 dated days and 8 stems (7 `.work`, 1 `.bio-data-hackathon`). 2023-05-12 → 2026-10-25, a page on **628 of 1,263 days (50%)**. By year: 2023 60 · 2024 237 · 2025 212 · 2026 127. |
| Notes | 1 file in `notes/` |
| Files per week, last 8 weeks (newest first) | 11 · 11 · 2 · 2 · 3 · 4 · 5 · 5 |
| **How late a day page is last written** (mtime − its date), all 636 | same day 410 · next day 131 · 2–6 days 53 · 7–13 15 · 14–30 13 · 31–90 11 · later 2 |
| The same for the 154 day pages of the last 12 months | same day 131 · next day 11 · 2–6 days 8 · 7–13 4 · **none later than 13 days** |
| Day pages written in the last 90 days (50) | all of them for a day within 13 days of the write |
| Edit log (`.pile/log`, 2026-10-09 → 10-25, 194 segments; a segment is written when a page is first opened or edited that day, `PLAN-v0-edit-log.md:34,151`) | Pages pile made (59, ULID ids, creation date from the ULID): of 102 segments, same day 53 · next day 15 · 2–6 days 22 · 7–13 11 · 14–30 1 |
| | Imported day pages more than 13 days old: 63 segments. 61 of them came in clusters of 3–24 pages within 1–3 minutes (24 at 16:46–16:47 today, 15 at 00:09–00:12 on 10-13), spread about a month apart across 2023–2026. That looks like tools sampling the corpus, not Sahil reading `[INFERENCE]`. Two stand alone. |
| Old pile's activity log (`.pile/index.db`, `kind`, `ts`, `canvas_date` only; 2026-05-17 → 07-12; 1,679 opens by the user) | today 63% · yesterday 6% · 2–6 days 15% · 7–13 1% · 14–30 6% · 31–90 2.5% · 7% for a bogus "2026-05-99". Only 12 dates existed then, so it says nothing about a year back. |

**What this shows.** Sahil *writes* only into the last two weeks. In the last year nothing was written to a page more than 13 days old. There's no clean record of how far back he *reads*: mtimes only record writes, and the old-page opens in the log look automated. So the claim "a person doesn't go to a year ago" holds for writing, isn't measured for reading, and the Stuff I've Seen tail argues for keeping the past one click away, not removing it.

**How big the groups would be today** (Sunday 2026-10-25, weeks starting Monday):
- Today 1
- Yesterday 1
- This week 5 days (+4 stems)
- Last week 7 days (+4 stems)
- Earlier in October 3
- older 608

With stems folded under their day, the four recent groups are **14 rows**. With rolling windows (Apple's) they'd be Today 1 · Yesterday 1 · Previous 7 Days 10 · Previous 30 Days 16.

Pages other than day pages, grouped by mtime:
- notes: 1 today;
- threads: 6 this week and 7 last week;
- agent: 1 this week and 1 last week.

**Cost.** Listing and stat-ing 636 files and reading every first line took 1.4 ms + 8.0 ms (Python, warm cache, 636 synthetic 2.8 KB pages in `/tmp`). Only the ~14 recent rows need first lines up front, about 0.2 ms. ⌘P already reads first lines for its labels (`quick_open.rs:1742-1746`).

### 3.4 Options judged

| Option | For | Against | Verdict |
|---|---|---|---|
| **0. Today's tree with labels:** day files read "Sun 25 Oct", `days/` starts closed | Trivial, and fixes the rawest part | The 636-row list stays; nothing puts recent pages first | Part of every option below |
| **1. Groups inside `days/`:** opening `days/` shows Today · Yesterday · This week · Last week · Earlier ▸ | Real folders untouched, no row appears twice, smallest change | You must open `days/` first. Notes and stems changed this week don't rise. Doesn't match "elements which prioritize…" | Close second |
| **2. Recent + Folders (recommended):** recent groups on top, the real tree below | Matches Sahil's sentence: the real directories, plus elements that put today first. Recent work across folders shows together. The past stays in the real tree, one click away. It's Finder's Recents above its folders. | Recent pages appear twice (in Recent and in their folder), as in Finder. Two orders in one view (date for day pages, mtime for others). | **Recommend**, as an option (default off, decision 10) |
| 3. One date-grouped list, no folders (Apple Notes' "Group by date", [Notes](https://support.apple.com/en-ca/guide/notes/apd000074a4e/mac)) | Simplest mental model | Doesn't show the actual directories, which Sahil asked for | No |
| 4. Search-first: ⌘P's empty state as the place for recents | Exists, and is strong for known pages (`PLAN-v0-core-flows.md:325-331`) | You can't see "what did I write last week" at a glance. Its recents are this window's history, not persisted. | Complement: give ⌘P's empty state the same groups |
| 5. Pinned pages | Keeps a lasting note at the top | With 1 note in `notes/` there's nothing to pin yet. It needs a store in `.pile/` ("pile never writes metadata into user files", `docs/archive/PLAN-shell-and-editor.md:143`). | Later, as a group above Today |
| 6. A month calendar (Obsidian's Calendar plugin, 3.18 M downloads, `docs/research/extensibility/obsidian.md:300`) | Shows the gaps (half of all days have no page) and jumps to any date | ~200 px of a 240 px sidebar, no first lines, and a grid of dates is a weak memory cue next to what was written | Later, inside Earlier or the Days view |
| 7. The Days view as a page (roadmap item 7) | Room for longer previews and stems | It's a page, not navigation beside the page | Complement; the sidebar groups are its compact form |

Calendar weeks match Sahil's words ("this week", "last week") and the earlier proposal. Rolling windows (Apple's "Previous 7 Days") never empty out. On a Monday "This week" is empty and is hidden, which is the cost of calendar weeks.

### 3.5 Design: Recent + Folders

```
┌ Files · Outline · Threads ────────┐
│ Today                             │  group headers: small, muted, not selectable
│   Sun 25 Oct  first line…         │  day page: weekday + date, then its first line, muted
│   notes/a-note                    │  a non-day page changed today, folder muted
│ Yesterday                         │
│   Sat 24 Oct  first line…         │
│ This week                         │  Monday → the day before yesterday
│   Fri 23 Oct  first line…   +work │  stems: a muted "+work", → unfolds them
│   Thu 22 Oct  first line…   +work │
│   Wed 21 Oct  …             +work │
│   Tue 20 Oct  …                   │
│   Mon 19 Oct  …             +work │
│ Last week                         │
│   Sun 18 Oct  …                   │
│   …  (7 days)                     │
│ Earlier ▸                         │  folded: Earlier in October · September · … · 2025 ▸ · 2024 ▸ · 2023 ▸
│ ───────────────────────────────── │
│ agent/                            │  the real tree as today, with day labels in days/
│ assets/                           │
│ days/                        636  │  closed by default in this layout
│ notes/                            │
│ threads/                          │
└───────────────────────────────────┘
```

- **Day pages** go into groups by the date in their name, so a page stays under its day however late it was edited, matching ⌥⌘[ / ⌥⌘] stepping (`PLAN-v0-core-flows.md:98-100`).
- **Stems** (`2026-10-23.work.md`) sit under their day as `+work`. → unfolds them.
- **Other pages** (`notes/`, any folder Sahil adds) go into groups by mtime, after the day pages, with their folder muted.
- **`threads/` and `agent/` stay out of Recent.** The Threads tab and the agent own them. This is decision 11.
- **Groups follow calendar weeks** starting Monday `[INFERENCE: following the Mac's own first-weekday setting would need reading AppleFirstWeekday; unprobed]`. Empty groups are hidden. At midnight the groups recompute, along with the "A new day" rollover (`PLAN-v0-core-flows.md:304-318`).
- **Keys:** ↑↓ move, ← → fold and unfold a group as for folders, ⌥↑ / ⌥↓ jump between groups (the 2026-10-13 proposal). The current page is drawn in ink, as today.
- **Private Mode** hides first lines and names through `crate::private::shown`, as the tree does now (`sidebar.rs:515`).
- **Touch:** the same rows at 44 pt in the panel. Earlier stays folded.
- **Where the option lives:** View → "Group by Date" (checked) and the same switch in Settings, remembered per pile in `.pile/settings.json`. When it's off, the tree is today's, with day labels.

### 3.6 First version and tests

- **v1:**
  - option 0 (labels, `days/` closed) for everyone;
  - option 2 behind the switch, with Today, Yesterday, This week, Last week and Earlier (months this year, then years);
  - stems under days;
  - other pages by mtime;
  - first lines for the visible rows only;
  - the earlier groups read lazily.
- **Later:** Pinned, the calendar, ⌘P's empty state with the same groups, and the Days view.
- **Tests:**
  - **Grouping as a pure function.** `(today, first weekday, entries) → groups`, at fixed times in three time zones, across a Monday, a Sunday, New Year and a DST change. `tests/midnight.rs` already tests the day rollover this way, and the edit log's after-midnight fix (commit 43e9636) uses the same fixed-time approach.
  - **`tests/sidebar.rs`:**
    - rows in a fixture pile shaped like Sahil's (a dated folder of 600+ pages, stems, one note);
    - group membership;
    - ⌥↑↓ jumps;
    - the current page shown in its group;
    - Private Mode;
    - switching the option keeps the selection;
    - a new day page appears under Today after midnight.
  - **Performance.** Opening the sidebar on a 636-page fixture must stay inside the frame budget used elsewhere (`SPIKES.md`); the probe above suggests well under 1 ms for the recent rows.
  - **Use.** After a week with the option on, Sahil judges it against the plain tree. The edit log's segments (names only), filtered for the tool bursts, show whether he opened anything in Earlier.

## 4. Decisions for Sahil

1. **Context menu shape:** marker rows that depend on the click (recommended) or Typora's Paragraph/Format/Insert submenus.
2. **Keys in the right-click menu:** keep showing them, against the HIG (recommended), or menu bar only.
3. **Unavailable Cut/Copy:** hide them (HIG) or grey them out (as now).
4. **Format menu keys:** keep ⌘0/⌘=/⌘- for text size and ⌘[ ⌘] for Back/Forward (recommended), or take Typora's meanings.
5. **Block conversion rules:** measure Typora's ⌥⌘Q/U/O/X/C before building (recommended), or write pile's own rules.
6. **iPhone bar contents:** Aa · - · [ ] · ⇤ · ⇥ · link · ⌄, or another set.
7. **Sidebar button:** always visible (recommended) or only on title-bar hover. In a narrow window it opens an overlay, or does nothing.
8. **Tree layout:** Recent + Folders (recommended) or groups inside `days/`.
9. **Weeks:** calendar weeks from Monday (recommended), the Mac's first weekday, or rolling 7/30 days.
10. **Default:** Group by Date off (recommended: "as an option"), or on.
11. **Recent's scope:** keep `threads/` and `agent/` out of Recent (recommended), or put them in.
12. **The removed formatting keys:** update `PLAN-v0-core-flows.md:201-203` ("No formatting shortcuts") to match the keys the new editor binds.

## Sources (outside, checked 2026-10-25)

- Typora: [Shortcut Keys](https://support.typora.io/Shortcut-Keys/) · [Menu.strings](https://raw.githubusercontent.com/typora/Typora-i18n/master/ko-KR.lproj/Menu.strings) · [Table Editing](https://support.typora.io/Table-Editing/) · [Images](https://support.typora.io/Images/) · [What's New 1.14](https://support.typora.io/What's-New-1.14/) · [Quick Start](https://support.typora.io/Quick-Start/)
- Obsidian: [Advanced formatting syntax](https://raw.githubusercontent.com/obsidianmd/obsidian-help/master/en/Editing%20and%20formatting/Advanced%20formatting%20syntax.md) · [Sidebar](https://raw.githubusercontent.com/obsidianmd/obsidian-help/master/en/User%20interface/Sidebar.md) · [File explorer](https://raw.githubusercontent.com/obsidianmd/obsidian-help/master/en/Plugins/File%20explorer.md) · [Recent Files plugin](https://github.com/tgrosinger/recent-files-obsidian) · [Calendar plugin](https://github.com/liamcain/obsidian-calendar-plugin)
- Notion: [Writing and editing basics](https://www.notion.com/help/writing-and-editing-basics)
- Apple Notes: [keyboard shortcuts](https://support.apple.com/guide/notes/keyboard-shortcuts-and-gestures-apd46c25187e/mac) · [format text](https://support.apple.com/en-in/guide/notes/apd1955d3b21/mac) · [group by date](https://support.apple.com/en-ca/guide/notes/apd000074a4e/mac) · [iPhone formatting](https://support.apple.com/en-us/118442)
- Bear: [Markdown in Bear](https://bear.app/faq/how-to-use-markdown-in-bear) · [hide the sidebar](https://bear.app/faq/hide-the-sidebar-and-note-list-on-mac-and-ipad/) · [sidebar](https://bear.app/faq/about-the-sidebar-in-bear)
- Apple HIG: [context menus](https://developer.apple.com/design/human-interface-guidelines/context-menus) · [edit menus](https://developer.apple.com/design/human-interface-guidelines/edit-menus) · [sidebars](https://developer.apple.com/design/human-interface-guidelines/sidebars) · [toolbars](https://developer.apple.com/design/human-interface-guidelines/toolbars) · UIKit [inputAccessoryView](https://developer.apple.com/documentation/uikit/uiresponder/inputaccessoryview)
- Dumais et al., [Stuff I've Seen (SIGIR 2003)](http://susandumais.com/siscore-sigir2003-final.pdf)
