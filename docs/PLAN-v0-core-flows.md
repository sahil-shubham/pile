# pile v0: the two core flows, specified to the detail

Status: **Plan, rev 3 (2026-10-09).** Child of `PLAN-roadmap.md` rev 4. Rev 2 settled the day boundary (midnight,
local), dropped ⌘N (today's pile is the one place you write), kept body-sized headings, and moved the edit log into
its own spec, `PLAN-v0-edit-log.md`. Rev 3 marks what's built: items say *(Built)* or *(Planned)*; a section
without a mark is planned. §11 lists what's still open.

The bar: someone who has used Typora, iA Writer and Obsidian should open pile, write for a week, and find nothing
they'd change. Every flow, key and edge case has to meet it.

---

## 1. The pile folder

```
~/Pile/
  days/2026-10-08.md            today's page (one file per day, created on the first keystroke)
  agent/SOUL.md                 the agent's character: a file you edit (live in a later step)
  agent/skills/<name>/SKILL.md  a skill, plus anything it needs: references/*.md, *.json, scripts/*
  .pile/                        app-private: the edit log (PLAN-v0-edit-log.md), perf.jsonl; later window state and cursor positions
```

- That's the whole layout. pile creates `days/`, `agent/skills/` and `.pile/` *(Built)*, and you can add anything
  else anywhere; ⌘P and the sidebar (planned) show it all.
- No titles, no folders to choose, no "new note": **today's pile is the one place you write.** It works like an
  endless canvas:
  - The page never ends. There's always empty space below the last line *(Built: the editor scrolls past the
    end)*.
  - Clicking anywhere in that space puts the caret at the end *(planned)*.
  - Whatever you're thinking goes on the pile; sorting it out is the agent's job later (roadmap step 2).

## 2. Pages and time metadata

### 2.1 Continuous page *and* time metadata

These don't conflict. The page is continuous (pile never inserts anything into your writing), and the time
metadata lives in the page's **frontmatter**, which is where Dendron put it in your `vault` repo:

```yaml
---
id: 5bd1c21e-ef52-4c68-bf86-90b159d1d029
title: Money
desc: ''
updated: 1618233460770
created: 1618233460770
---
```

pile's version, for every page pile creates:

```yaml
---
id: 01J9ZK3Q6V8M2T4N7R1B5C0D9E
created: 2026-10-08T09:14:03+05:30
---
```

### 2.2 What's different from Dendron, and why

| Choice | Why |
|---|---|
| `id` is a ULID, written once and never changed | Survives renames and moves; the agent's links (roadmap step 2) point at ids, not paths. Sorts by time |
| ISO 8601 with UTC offset instead of epoch ms | Readable in any editor, honest about time zone. Dendron's epoch ms are still read |
| No `updated`; the edit log knows when every part changed | Saving never rewrites the frontmatter, so a save makes no metadata diff and no sync conflict. Pages written before 2026-10-12 keep their `updated` line as ordinary text that pile never changes. (Dendron bumped `updated` on save, which made noisy diffs) |
| No `title` / `desc` | Naming is the chore we're removing; the first line is the title wherever one is needed |
| **Files pile didn't create are never given frontmatter** | A one-off `README.md`, a skill's JSON or a script stays byte-for-byte yours. Their created/updated come from the filesystem (birth time / mtime) |
| Shown as one quiet line, not as YAML | *(Planned.)* The frontmatter block is folded and dimmed in the styled view ("Thu 8 Oct · edited 14:32", the edit time from the log). ⌘/ shows it raw. Needs a programmatic fold in base `Editor`. *Today the editor shows only the body; pile writes the frontmatter around it* |
| Hand edits respected | Change `created` yourself and pile keeps it. Invalid frontmatter is left alone and reported in the quiet line |

### 2.3 Time *within* a day: the edit log

A day page covers hours. "When did I write this paragraph?" can't come from file-level timestamps, and putting
timestamps in the text breaks "pile never inserts anything". So every change is recorded in a write-ahead edit
log in `.pile/`. It can rebuild any document at any moment and recover typing a crash would otherwise lose.

The format, durability, recovery rules and reader are specified in **`PLAN-v0-edit-log.md`**. Files pile didn't
create are known by their path; one renamed or moved while pile was closed keeps its history when it's opened at
the new path, as long as its content didn't change too (edit-log spec, Doc identity).

## 3. Window model (Typora)

Typora: one document per view, a sidebar you toggle for files and the outline, quick open, and files outside the
current folder opening in their own window (`research/notes-corpus.md` §B 3.8). pile, the same.

*(Built, 2026-10-09, except where marked.)* Window routing is `crates/pile/src/windows.rs`; a window's view is
`pad.rs`; flows are tested in `crates/pile/tests/open.rs`.

- **The main window is your pile.** It shows one document. The sidebar is hidden by default; ⌘⇧L toggles it.
  *(Animated 2026-10-31, `pad/reveal.rs`)*: on the Mac it slides in from the window's left edge as the page makes
  room (200 ms, easing out, so it answers at once) and back out as the page takes the room again (160 ms, easing
  in: it leaves sooner than it came). The writing column moves over with the page and keeps its width meanwhile,
  so its text is wrapped again at most once. Toggled midway it turns back from where it is; with Reduce Motion it
  is there or gone at once. Frames are asked for only while it moves; at rest it's replayed as before. The
  iPhone's panel keeps its own slide.
- **Sidebar**: three views, switched with ⌃⌘1 / ⌃⌘2 / ⌃⌘3 (Typora's keys, and one more):
  - **Files**: the folder tree, with `days/` newest first.
  - **Outline**: the headings of the current document; Enter jumps.
  - **Threads**: the threads about the current page (`PLAN-threads.md`); Enter opens one.
  - The sidebar is fully keyboard-driven: ↑↓ move, Enter opens, Esc returns focus to the page.
- **On launch** the main window shows **today's pile** with the caret at the end: you're always adding to the pile.
  On a new day, that's an empty page. *(Built; keeping the caret in the upper third is planned.)*
- **Inside the main window**:
  - ⌘P, the sidebar or a Finder open of a file under `~/Pile` shows that file in place.
  - ⌘[ / ⌘] go back and forward through what you've viewed, like a browser; each document keeps its caret (the
    view scrolls to it). Also Go → Back / Forward, and the ‹ › buttons in the title bar.
  - **The mouse and the trackpad too** *(Built, 2026-10-30, `pad/swipe.rs`)*: a mouse's back and forward buttons,
    and the system's three-finger swipe (and the mice that send it), do what ‹ › do. Two fingers across the
    trackpad when System Settings' "Swipe between pages" says two fingers (read at each swipe), decided as Safari
    decides: a gesture that starts more across than down, toward a page there is to go to, over nothing that
    would scroll that way (a wide table not at that edge, an image page zoomed past the window's sides), is a
    swipe; anything else scrolls to the end of the gesture, so a table scrolled to its edge needs a new gesture.
    The page moves a little with the fingers while a ‹ or › comes in from that side, dark once letting go goes
    there (100 pt across); let go short of it, or brought back, nothing. Momentum never swipes. Not over the image
    viewer, the picker or a menu. The iPhone keeps its own edge swipe.
  - ⌘T returns to today (from any window). ⌥⌘[ / ⌥⌘] step to the previous/next day that has a page.
- **Files outside `~/Pile`** (Finder, `pile path`, drag onto the Dock icon) open in the window whose folder holds
  them (the closest one), or in **a new window rooted at the file's folder**; ⌘P and the sidebar search that
  folder.
- **A new window on purpose** *(Built, 2026-10-16)*: ⌘↩ instead of ↩ in ⌘P / ⌘⇧F, ⌘⇧-click on a link, or Vim `gD`
  opens the file in a new window on the same folder (a link to nowhere gives `gd`'s notice; web links open in the
  browser).
- **One window per file, one writer per file** *(Built, 2026-10-16)*: a file already on screen gets its window
  brought forward (at the line asked for) instead of a duplicate, however it's asked for: Finder, ⌘P, the
  sidebar, a link, ⌘[ / ⌘], day stepping, ⌘T. A thread note open in a card closes the card when it opens as a page;
  while the card's answer is still coming in, the page stays and says so. Underneath, `pile_core::Doc` refuses a
  second open of a file in the process (`ResourceBusy`), and every save writes its own temp file.
- **Folders** open as a window rooted at the folder, with the sidebar showing it and "⌘P to open a file here".
- **What a document is:** a page pile created (a ULID `id` and `created` in its frontmatter: day pages) shows its
  body; pile writes the frontmatter once and never changes it. Every other file, including Dendron notes and skills
  with their own frontmatter, is edited whole and pile adds nothing to it. Markdown files are styled; other text
  is plain.
- Every window remembers its frame, sidebar state and last document, per folder (`.pile/windows.json`). Closing
  the main window doesn't quit; ⌘Q does, and the Dock icon brings it back on today.
- **No system title bar.** pile draws its own *(Built)*:
  - 40 px tall and the page's colour, with the window buttons inset at (16, 13): centred in the bar, on one line
    with the buttons and the title (the week strip's labels too; their dots hang below) *(2026-10-30)*.
  - **Icons** *(Built, 2026-10-31, `docs/research/icons.md`)*: seven Lucide glyphs at stroke 1.5
    (`crates/pile/assets/icons`, ISC with Feather's MIT for the chevrons), compiled in and painted straight from
    their bytes (`pile::icon`), so they need no asset source (the iPhone can't register one) and cost a frame one
    atlas lookup each.
  - **Sidebar, back and forward** right after the window buttons, on every page *(Built, 2026-10-29; the sidebar
    button and the icons 2026-10-31)*: the sidebar button does what ⌘⇧L does and is in ink while the sidebar
    shows; back and forward (Lucide chevrons) do what ⌘[ / ⌘] do. 22 pt squares, 16 pt glyphs, 6 pt between the
    sidebar and back. Each names itself and its key in a tooltip ("Show Sidebar  ⌘⇧L", "Back  ⌘[") and to
    accessibility (label, key, the sidebar's toggled state). Muted like the dim week strip, they fade up to full
    strength under the pointer the same way, with a faint tint behind. With nothing to go back or forward to,
    one is fainter, doesn't light up, and a press there moves the window like the rest of the bar.
  - **Share** at the right, on any page pile would share: notes, day pages and their stems *(Built,
    2026-10-31; day pages too since the same day, sharing.md §1)*: what File → Share… and **⌘⇧S** do (free in
    every keymap: gpui-base's, pile-editor's, the viewer's, and Vim takes no ⌘ keys): a popover under the button
    (on the iPhone the same as a compact sheet from the bottom), 320 pt wide and as tall as the note needs: it
    opens once the notes it links to are listed, with the same rows in every state, so it never changes size
    while it's open (redone 2026-10-31 from Sahil's screenshots). On a day page the button sits right of the week
    strip and never
    over it. Top to bottom: a title ("Share this note" / "Share this day"), "Anyone with the link can read it."
    ("…this whole day." on a day page), the link field, the options, a one-line status line (empty when
    there's nothing to say), and a row of 32 pt buttons. Not shared: the field says "The link appears here once
    shared"; the options are the notes it links to (a day's stems too), unticked, under "Also share:" (four and
    half of the next show; more scroll), and "Let search engines list it"; then a full-width Share, which becomes
    a spinner and "Sharing…", dead, the same size, while it works. Shared: the link in the field,
    cut in the middle, with Copy in it (a check and "Copied" for 1.5 s), and under it the same options, saying
    what's published ("Also shared:", ticked where shared; search engines as set): changing one waits for
    Update. The status line says "Shared · 5 min ago" or "Changed since shared" (the note saved, or an option
    changed, since; or for a moment "Updated" / "Unshared"); Update (outlined; "Updating…" with a
    spinner) and Unshare… (quiet, red). Unshare asks in the same place ("Unshare? The link stops working." with
    Cancel / Unshare), then "Unsharing…", then the popover is the not-shared one. A failure goes in the status
    line in red with Try again. ↩ presses what's in focus (the state's main button at first; a ring shows it),
    ⇥ / ⇧⇥ move along, ⌘C copies the link, Esc or a click outside closes it; nothing is drawn while it's closed,
    and the spinner asks for frames only while something works. Once the note is
    shared, a 5 pt accent dot on the button's corner ("Shared · Share…" in the tooltip). Whether it's shared is
    read off the UI thread when the note opens and after any share or unshare, never per frame. A failed save
    and "Today →" sit to its left.
  - **The iPhone's top bar** *(Built, 2026-10-31)*: the sidebar button at the left (it brings out the panel) and
    Share at the right, 44 pt targets with 18 pt glyphs, muted and tinted while pressed. No back or
    forward (no room, and the edge swipe is the panel's).
  - **Drawn only when it changes** *(Built, 2026-10-31, `pad/titlebar.rs`, render-cost.md E2)*: the bar is a view
    of its own; each frame the page compares what the bar was drawn from (the page and its title, the week's
    listing, brightness, dots and today, back and forward, the buttons' fades, the sidebar, the shared dot, a
    failed save or backup, Vim's line, "Today →", touch mode, the appearance) and draws it afresh only if that
    changed; otherwise GPUI replays its last paint. Typing never draws it again.
  - The day ("Friday, 9 October 2026", or the file name) in the centre, in the small muted size, kept clear of the
    buttons on both sides (cut short with "…" in a window too narrow for it).
  - **On a day page or one of its stems, that day's week instead** *(Built, 2026-10-29, look.md §20)*:
    `Mon 26 … Sun 1 Nov`, Monday to Sunday, the first day of a new month with its month. Dim (muted) at rest; it
    fades to full strength while the pointer is over it (150 ms, easing out, so it answers at once) and back when
    it leaves (200 ms, easing in and out, so a pointer passing by barely stirs it); turned back halfway, it goes on
    from where it is. Frames are asked for only while it fades. With macOS's Reduce Motion it switches at once
    (read when pile starts). The open note's day sits in a tinted chip; today's label is bold in the accent
    whichever day is open. Under each day, **a dot per note**, in order: its page once it exists (pile makes it on
    the first keystroke; the open day's counts from its first letter), then its stems by name
    (`days/2026-10-14.work.md`), each stem's own stems right after it (`trip`, `trip.packing`, `trip-x`), case
    aside. Up to four: **four dots mean four notes or more**. The open note's dot is the accent, every other dot
    the strip's colour; a note past the fourth lights the fourth. Listed from one reading of `days/`, names only,
    when a day page or stem is shown, a stem is made, or the window comes back to the front. Clicking a day opens
    its page, empty days too (nothing is made until you write); ⌥⌘[ / ⌥⌘] (Vim too) move the chip. Pressing a day
    doesn't move the window; the rest of the bar still does. A window too narrow for the week beside the buttons
    shows the date. The full date stays the window's title. The iPhone keeps the date: seven days fill its top bar
    edge to edge, narrower than a finger, and there's no pointer to brighten them.
  - The save state on the right (§5).
  - Dragging its empty space moves the window; double-clicking it does what the system title bar would (System
    Settings' "Double-click a window's title bar to": zoom, fill, minimise or nothing). The bar is pile's alone
    (gpui's `app_owns_titlebar_drag`): before, AppKit kept the system title bar's strip at the window's top for
    itself, moving and zooming the window from a press there, the buttons included, so a quick double click on
    the sidebar button zoomed the window. Now a button takes both presses
    of a double click as two clicks (the sidebar out and back, back twice; an unusable one swallows the second),
    and a double click counts only if its first press reached the empty bar too, so one on "Today →", which goes
    away under the first click, never zooms *(2026-10-31, `crates/pile/tests/titlebar.rs`)*.

  The window keeps a system title (the same text) for Mission Control and the Window menu. There's no toolbar
  or status bar; chrome appears only when asked for.

## 4. The editor

> **Superseded for markdown by `PLAN-editor.md` (2026-10-10).** This section describes the editor as built today
> (gpui-base `Editor`, styled source). pile-editor replaces it for markdown at tranche E6; until then this is what
> runs.

**In plain words:** the editor is the part that handles typing, the caret, selection, undo, line wrapping and
drawing text. v0 has exactly one, used for day pages, `SOUL.md`, skill files, JSON and scripts alike: gpui-base's
`Editor` (`research/editor-crates.md` §2).

### 4.1 Styled source (the iA Writer model)

Every character you typed stays on screen; markdown is styled so the structure reads at a glance. *(Built, except
where marked: `pulldown-cmark` roles map to styles in `crates/pile/src/markdown.rs`; markers are faint; nothing is
hidden.)*

| Markdown | Looks like |
|---|---|
| `---` frontmatter at the top of a file | Muted, as data: never styled as headings or quotes *(built)* |
| `# Heading` | `#` dimmed; heading text bold, in the text's colour (ink, not the accent: size and weight mark a heading, and blue means only a link, look.md §17, built 2026-10-29). Same size as body text (base `Editor` has one line height; that's also iA Writer's look) |
| `**bold**`, `_italic_`, `~~strike~~` | Rendered bold / italic / struck; the markers dimmed |
| `` `code` `` | Tinted background; markers dimmed |
| `[text](url)` | Text in link colour and underlined, in a heading too (only the linked words); `(url)` dimmed and not underlined; ⌘-click (or Vim `gd`) follows it *(following built, `PLAN-stems.md`)* |
| `https://…`, `<https://…>` | In link colour and underlined (not the `<` `>`), ⌘-click (or Vim `gd`) opens it in the browser. A bare address ends as GitHub ends it: trailing punctuation and an unmatched `)` aren't part of it; not inside code *(built)* |
| `- item`, `1. item`, `- [ ] task` | Markers dimmed; done tasks dimmed and struck. A wrapped item continues under its text, past the marker; a guide line runs beside each nesting level, through wrapped rows, and stops where the list ends (blank lines carry only the guides shared above and below) *(built; gpui-base patches, `vendor/README.md`)* |
| `![alt](path)`, `![[name.png\|500]]` | Its own colour, not a marker's grey: the alt text or name in violet, `![`, `](path)`, `![[`, `\|500]]` in a quieter violet, so an image line doesn't read as prose. Obsidian embeds count only for image files (`![[a note]]` is left alone) and not inside code *(built)* |
| `> quote` | `>` dimmed; text in a quieter colour |
| Fenced code | Fence lines dimmed; body styled as code. Highlighting by language (`syntect`) is *planned* |
| Frontmatter | Not in the editor today (pile writes it around the body); folded to the quiet line is *planned* (§2.2) |

- The styling is a `HighlightStyle` layer (colour, weight, style, background, underline, strikethrough,
  `fade_out`). It's recomputed from `pulldown-cmark`'s offset iterator on every change: a full reparse, ~0.1 ms on a
  25 KB page (`SPIKES.md` S1).
- HighlightStyle has no font family or size, so inline code can't switch to a monospace font. The tinted
  background carries it.
- *(Planned)* **⌘/** turns the styling off (raw source); again turns it on. **Non-markdown files** get `syntect`
  highlighting, the mono font and line numbers.
- **Fonts** *(built)*: one monospaced family from the installed fonts (Iosevka, else Menlo), column and size in
  "Column, type and margins" below. ⌘= / ⌘- size is *planned*.
- Light and dark follow the system; one carefully tuned theme each. No theme picker in v0.
- **The style system** (`crates/pile/src/style.rs`) is the only place colours, type and spacing are defined
  *(Built)*:
  - colour roles: `paper`, `ink`, `muted`, `faint`, `accent`, `selection`, `danger`;
  - type: one monospaced family, body size, line height, small size;
  - space: column, top margin, side margin, chrome inset, title bar height, window-button position;
  - caret: steady (no blink), thin 2 px; in Vim's Normal mode a block one cell wide (§4.3). The steady caret
    needs the vendored gpui-base patch (`vendor/README.md`).

  Light and dark are two sets of the same tokens. They are projected into gpui-base's theme and the editor's
  colours, and switch when the system appearance changes. Views read `Style::get(cx)` and never hard-code a value.
  The page's font comes from the installed fonts (below).

**Column, type and margins** *(built)*: one monospaced font for the whole page, from the installed fonts (pile
bundles none): **Iosevka**, from Sahil's xydark Typora theme (installed in `~/Library/Fonts`), else **Menlo**,
which every Mac has (`style::FAMILIES`). 16 px, 1.65 line height. Headings, bold and italic stay in the same family,
so every character on the page is one cell wide: Vim's block caret is the same width everywhere, and soft wrap
(which measures in the regular weight) is right for bold too. The column uses the space there is, in Typora's
steps: **854 px** of text, **964** in windows from 1400 px, **1140** from 1800 (its Night theme's `#write`
max-width less padding, measured on screen), rounded down to whole characters: 106, 120 and 142 in Iosevka.
Centred; no line numbers and no fold gutter (gpui-base reserves 18 px for fold icons unless folding is off).
Beside the sidebar or the Ask panel, or in a narrow window, the column narrows to the page (32 px each side),
still in whole characters (`Pad::column`).

**Narrow windows** *(built)*: the page keeps at least 360 px. The sidebar folds away first (and returns when the
window widens; focus moves to the page if it was in the sidebar), then the Ask panel takes the whole window.

### 4.2 Writing aids (ours, since the editor has no on-Enter rules)

- **Enter** in a list or task item continues it (`-`, `*`, `1.` → `2.`, `- [x]` → `- [ ]`). Enter on an empty item
  removes the marker and leaves a blank line, so what you type next is a new paragraph, not part of the last item.
  Same for `>`. *(Built.)*
- **Tab / ⇧Tab** on a list item nests/un-nests it by two spaces; elsewhere they keep the editor's behaviour.
  *(Built.)*
- **No formatting shortcuts.** You type the syntax (`**`, `_`, `~~`, `- [ ]`, `[text](url)`) and the styling shows
  the result. Enter and Tab above stay because they follow from what you typed, not a command. (⌘B/⌘I/⌘↩ were
  built and removed, 2026-10-09.)
- *(Planned)* **F8 focus mode**: everything but the current paragraph fades (`fade_out`). **F9 typewriter mode**:
  the caret line stays vertically centred.
- *(Planned)* **⌘F** find, **⌥⌘F** replace (the editor has search; the find bar is ours, small, at the top of the
  column).
- IME, emoji, dictation and undo/redo come from the editor. Undo is logged as `src: undo` *(Built)*; Japanese
  input and emoji through a real input method are still to be checked (`SPIKES.md` S1).

### 4.3 Vim keys *(built, off by default)*

pile → Vim Keys turns them on in every window; `editor.vim` in `.pile/settings.json` remembers it.

- **How:** the `pile-vim` crate (`crates/pile-vim`, no GPUI; serde_json for VS Code's and Zed's settings) is a state machine: a key and the page's text go in, effects
  come out (edits, caret moves, selections, the clipboard, undo/redo). The pad sees every key first through a
  keystroke interceptor while the page has the caret, and applies the effects through the editor. Vim's edits are
  ordinary editor changes: one undo step each, logged as `key` like typing, attributed and in the line's age.
- **What:** Normal, Insert, Visual and Visual Line modes; counts; `h j k l w b e W B E 0 ^ $ gg G { } f F t T ; , %
  + -`, Ctrl-D/U; `j`, `k` and the arrows go by displayed row (a count or an operator makes them lines, `3j` and
  `dj`; Sahil, 2026-11-20), `gj`/`gk` the same, counted in rows; the operators `d c y > <` with any motion or text
  object (`iw aw iW aW`, quotes, brackets, `ip ap`), doubled for whole lines; `x X s S r D C Y p P J ~ u` Ctrl-R;
  `i a I A o O` (`o` on a list item continues the list, like Enter); `.`; `/ ? n N * #` (plain text, smartcase); `:w
  :q :wq :x :N :$`, `ZZ`; Tab and ⇧Tab in Normal and Visual mode nest list items and move them out, as the page's
  own keys (a count repeats them), and change nothing else.
- **Leaving Insert mode:** Esc, Ctrl-[, and the writer's own escapes, never pile's: the Insert-mode mappings of two
  or three plain keys to Esc (`inoremap jk <Esc>`, `vim.keymap.set('i', 'jk', '<Esc>')`) and `timeoutlen`, read from
  Vim's, Neovim's (with LazyVim's 300 ms), IdeaVim's, the pile's `.obsidian.vimrc`, VS Code's and Zed's config
  (`pile_vim::config`) when Vim keys turn on and again when a file changes (a `stat` every 2 s while they're on,
  `crates/pile/src/vim_config.rs`). The first keys are typed and taken back when the last comes in time, so a
  `natuurlijk` without such a mapping stays a word. Other mappings (normal-mode remaps, a leader of one's own) aren't
  followed yet.
- **Refused by name:** a Vim command pile's Vim lacks (`MISSING`, `MISSING_EX` in `crates/pile-vim/src/lib.rs`:
  registers, marks, macros, Replace mode, `gu gU g~ gq`, `=`, `!`, `z…`, `[ ]`, `H M L`, `( )`, sentence and tag
  objects, Visual Block, the jump list, `:s :g :! :r :e :set` …) says "pile's Vim doesn't have marks (ma) yet" in the
  page's notice and runs nothing: the keys it takes are swallowed (a mark's name; the motion after `gU`; the whole
  command after `"a`), where they used to run as other commands. `"+` and `"*` are the clipboard and work.
- **`:q!` and `ZQ`:** refused, with why ("pile keeps every keystroke, so :q! has nothing to throw away: u takes
  changes back, :q closes"). There's no unsaved state to drop; closing would keep what `:q!` promises to throw away,
  and going back to the page as it opened could take a whole day of writing with one habit. `:q`, `:wq`, `:x`, `ZZ`
  save and close.
- **Undo:** `u` and Ctrl-R take back one Vim change at a time, as Vim does: an Insert session together with the
  command that started it (`o`, `cw`, `A`…) up to Esc, and a command that edits in several places (`3J`, `.`).
  This holds an undo group open in the editor (a gpui-base patch, `vendor/README.md`); ⌘Z, a new page or turning
  Vim off ends it. Unlike Vim, a session left open isn't one step of everything in it: a paste is a step of its
  own, and so is the writing after a pause of two minutes or after the window was in the background
  (`PLAN-editor.md` D6). An undo that takes back writing from before a pause says where it's kept.
- **Leader keys** (Space, then): `Space` find a file, `/` search text, `e` the sidebar's files, `o` the outline
  (`e` / `o` again from the page closes it), `a` the Ask panel, `t` today.
- **Where things show:** in Normal mode a solid block as tall as the type and as wide as the character under the
  caret (an `n`'s width on an empty line), with the character on top in the page's colour, bold or italic as the
  page styles it (pile paints it; the editor's caret is a fixed width); the thin caret in Insert and Visual (where
  the selection shows the extent); the command being typed, the `/` or `:` line, or VISUAL on the right of the
  title bar.
- **Choices:** yanks and deletes go to the system clipboard and `p` pastes from it (`clipboard=unnamed`); a mouse
  selection is Visual mode; each page opens in Normal mode; ⌘ shortcuts are always pile's. ⌥↩ (Edit → Open Link, as
  Obsidian) follows a link for everyone, as `gd` does in Vim.
- **Not yet** (refused by name, above): registers, marks, macros, Replace mode, Visual Block, `.` after a Visual-mode
  change, regex search; and keys typed through an input method (Japanese, Chinese, Korean), which go to the input
  method first.

### 4.4 Images *(built: `crates/pile/src/images.rs`)*

Images live in the folder, not wherever they came from, and a note refers to them with a plain relative link.

- **Dropping** image files on the page, or **pasting** a copied image (a screenshot copied with ⌃⇧⌘4, "Copy
  Image") or image files copied in Finder, copies each into the window's folder at `assets/<16 hex of
  BLAKE3>.<ext>` and links it at the caret, on its own line: `![Screenshot …](../assets/3943423e1547e5f1.png)`.
  The original can then be moved, renamed or cleaned away (screenshots' temporary folder) and nothing breaks;
  the same image twice is stored once. One undoable edit, logged as a paste. Other files dropped are left out
  for now, with a notice. A drop lands at the caret, not under the pointer (the editor has no point-to-offset
  lookup).
- **Finding** an image: Markdown's `![alt](path)` and Obsidian's `![[name.png]]`, `![[folder/name.png|500]]`. Looked
  for next to the note, then from the window's root (Obsidian's links are vault-relative), then by file name
  anywhere in the folder (listed off the UI thread when first needed, again when an image is missing and the list
  is over 10 s old). pile never rewrites a link to do this. Web images (`http…`) aren't loaded.
- **Seeing** it: while the caret is on a line with an image, the image shows in a card just under the line, over
  the text, at its own size or scaled to fit beside the column and in under half the page; above the line when
  there's no room below. Moving off the line hides it. A missing image says "Image not found: …" there instead.
  The editor draws every row at one height, so images can't take space between lines (that's the parked editor
  plan).
- **Notes too** *(built 2026-10-29, `PLAN-stems.md` "Peeking at a link")*: the caret on a link to a note shows the
  note, read-only, in the same kind of card under the line (over the text, above when there's no room below),
  with its title and path; off the link it goes. The link the caret is on decides, not the line.
- **Memory:** the preview decodes its one image itself, at most 1,600 px on its long side (~6 MB), off the UI
  thread, and frees it from the GPU when the caret moves on. GPUI's own image loader would keep every image it
  ever showed.

## 5. Saving: there is no save

*(Built for day pages, except external-change watching while open.)*

- Autosave 300 ms after typing pauses, and on blur, day change, window close and quit. **There is no save
  command**: saving is pile's job, not the user's.
- **A writer thread per open page** (`crates/pile-core/src/writer.rs`) owns the file and the edit log and carries
  out update, save, sync and close in the order they were sent. The UI decides *when*: it batches editor changes
  for up to 100 ms and sends them, asks for a save after the pause, asks for a log sync every 2 s while typing, and
  reads the writer's results (saved, failed) on its tick. **The UI thread never waits on the disk**, except to let
  the writer finish when quitting or when the day changes.
- **Write-ahead**: every change reaches the edit log within 100 ms, *before* the file is written. A crash between
  file saves loses nothing the log has (`PLAN-v0-edit-log.md`, durability and recovery). The next launch replays
  the rest.
- **Atomic**: write a temp file in the same folder, `F_FULLFSYNC`, rename over the original, `fsync` the folder. A
  crash or power loss leaves the old file or the new one, never half of one.
- **Lossless**: bytes you didn't touch are never rewritten. Line endings, trailing newline, encoding and file
  permissions are kept. Saving a file you opened and didn't change writes nothing. Saving never rewrites
  frontmatter, pile's own pages included: when each part changed is in the edit log, not the file.
- *(Built 2026-10-27, `PLAN-sync.md` Sync 4, but the file watcher)* **External changes while open** (git pull,
  another editor, Dropbox): detected at every save (by what the file holds) and when the window becomes active; saves
  swap the file in (`renamex_np(RENAME_SWAP)`) and check what came out, so a change landing mid-save is
  caught too. Nothing is written over it: the change is recorded as edits from outside pile, merged with any unsaved
  typing, and the page shows both; nothing asks which side wins. A file moved or deleted outside while open isn't
  made again; saves say so and the typing stays in the history. (Replaces the *Keep mine · Take theirs · Compare*
  banner planned here before 2026-10-18.)

  Changes made while pile was closed are folded in on open; if you also had unsaved writing, yours is kept in the
  log and a notice under the title bar says how to get it (⌘⇧H).
- **Silent saving, loud problems** *(Built)*:
  - Nothing says "saved": saving always happens, so a message about it is noise.
  - When a save fails (read-only file, permission denied, disk full, a deleted folder), pile's title bar says so
    on the right in `danger`; the next change retries.
  - Nothing pops up and nothing asks.
- **The line's age** *(Built)*: when the page is still for a second (no typing, the caret and scroll at rest,
  nothing selected), the caret's line shows, faint, after its end, when it last changed and what changed it: "You,
  3 days ago", "Agent, 5 min ago", "Outside pile, yesterday". It comes from the edit log (`pile_core::ages`
  replays the history on a background thread when a page opens, then follows typing; edits made before it
  arrives are applied to it), so it covers every session. Text from before pile first opened the file has no age
  and shows nothing.
- Day pages: the file and its frontmatter (`id`, `created`) are created on the first keystroke of the day, so an
  empty day leaves no file.
- **The day starts at midnight** in your Mac's current time zone. A page's date is the local date of its first
  keystroke, so travelling across time zones never renames a page. The main window gets you writing on today's
  page without taking you away from something you chose *(Built, 2026-10-20; coming back after a night,
  2026-10-30, `crates/pile/src/pad/day.rs`)*:
  - **Writing across midnight is never interrupted.** Past midnight you keep typing into the page you're on. If
    it was today's page, the window moves on to the new day's page at the first minute without typing (a
    once-a-minute wall-clock check, as backups use), with the notice "A new day"; ⌘T, or bringing pile forward,
    moves at once. Any other page stays.
  - **Back after a night away, a day page gives way to today's.** Away means three hours or more since you were
    last at the window (a key, a page shown, pile coming forward or going behind) with the date changed since: the
    Mac asleep, pile behind another app, or just left. Whichever day's page the window was on, today's or one you'd
    stepped back to, it comes to today's page, with "A new day"; the page it left is a step back (⌘[). That happens
    when pile comes forward, or at the first key, before the key lands (the first word of the morning is on
    today's page, and Vim's Insert mode carries over, so it isn't read as commands), or at the minute check while
    you're still away. The Mac's timers count only time it's awake, so a sleeping Mac's first key can come before
    its minute check: the wall clock is what tells a night from a minute. A break across midnight shorter than three
    hours, or a long one within the day, keeps the page you chose.
  - **A note you chose stays.** On a stem or any other note, back after a night away, the note stays and writing
    goes on there; the title bar's right side says "Today →", quiet as the week strip at rest (whose today label
    is in the accent anyway), a click from today's page as ⌘T is. It goes once another page is shown.
  - **A launch** opens the main window on today's page, whatever it showed when pile quit. Started by opening a
    note (Finder, `pile path`), it opens on that note; today's page opened that way follows the day as above.

## 6. The picker: files and text

*(Built: `crates/pile/src/quick_open.rs`; text search is `pile_core::search`.)*

Two ways in, one panel, never a prefix that switches modes inside the input:

| | Files | Text |
|---|---|---|
| Vim keys (Normal mode; Space is the leader, as in LazyVim) | `Space Space` | `Space /` |
| Without Vim | ⌘P | ⌘⇧F |

- A panel over the document: one input, a list below. Both work on the window's folder (`~/Pile` for the main
  window), walked with ripgrep's rules: hidden entries, `node_modules`/`target` and what `.gitignore` excludes are
  left out (`files::walk`).
- **Files**: fuzzy match (`nucleo-matcher`) on the path and, for day pages, the label "Thu 8 Oct 2026 · first
  line…"; recent files (this window's back/forward list) rank higher.
- **Text**: every line that contains what you type, as plain text, case-insensitive unless the query has a
  capital (smart case); most recently modified files first, as `path:line  the line`. ripgrep's searcher reads one
  file at a time on a background thread and hands each hit over as it's found; nothing is indexed or held, the
  next keystroke stops the search before it, and it stops itself at 500 hits. Binary files (images) are skipped.
  On your journal (615 days) the first hit lands in about 5–10 ms and a full pass takes under 10 ms.
  **No flicker:** while a new search runs, the last query's lines (or its "No lines match") stay; the new ones
  replace them in one go once they fill the list or the search ends. "Searching…" shows only if nothing has come
  back after 250 ms. A row's line starts a little before its first match when the match would be out of view.
- **Moving**: the caret starts in the input, with no row highlighted (Enter opens the first row). ↓ (⌃N, ⌃J) goes
  into the list, highlighting the first row, and the **preview** of the highlighted file opens to the right of the
  list: the panel widens (to 1280 px at most, within the window) while the list narrows to about 40 % of it, and
  the preview grows taller than the list if the window has room (120 ms, ease-out: Sputlit's bar). ↑ (⌃P, ⌃K)
  from the first row goes back to the input and the preview folds back the same way. Esc goes back to the input,
  then closes. The preview reads only that file (its first 256 KB) and shows it styled like the page, from the top
  or from a few lines before the hit, with the hit's line marked; it's laid out at its full width from the start,
  so the text doesn't rewrap as it opens. An image shows as itself, fitted to the preview and never enlarged
  (decoded off the UI thread at most 1,600 px, its GPU texture freed when the preview moves on or the picker
  closes); any other binary file (a NUL early on, or not UTF-8) says "Binary file · size".
- Enter opens in this window, ⌘Enter in a new one; a text hit opens with the caret on its line (a pile page's
  hidden frontmatter counted, as in the file).
- No commands here yet.

## 7. Opening any file: the routes

*(Built except where marked. `pile path` hands off through Launch Services with a `pile://open?path=…&line=…` URL
instead of the socket first planned: the system already delivers to the running app or starts it, and there's
nothing to listen on. Pile is an "Alternate" handler for markdown, text and folders, so it shows in Open With
without taking over; make it the default from Finder's Get Info.)*

| Route | Result |
|---|---|
| Finder double-click (pile set as default for `.md`, `.markdown`, `.txt`) or "Open With → pile" | §3 rules (inside `~/Pile` → main window; outside → its own window) |
| Drag a file onto the Dock icon or a window | Same |
| `pile path[:line]` in a terminal | Same; caret at `line`. Handed to the running pile (or it starts) and the command exits immediately |
| `pile .` / `pile folder` | That folder's window. If pile wasn't running, only that window opens, not today's page too (the same holds for anything Finder or the Dock starts pile with); ⌘T brings today |
| bare `pile` (the installed app's `~/.local/bin/pile` link, which `scripts/bundle.sh --install` makes) | Brings pile forward, starting it if needed; never a second pile on the same files |
| ⌘O | System open dialog (GPUI can't start it in a given folder, so macOS shows the last one used) |
| ⌘P / ⌘⇧F / sidebar | Within the window's root |
| Binary or non-UTF-8 file | A quiet card with the file's name, size and "Open in default app". Never garbled text |
| Image file pile can read (PNG, JPEG, GIF, WebP, BMP, TIFF) | The image as the page: fitted to the window at its own DPI, centred, never past 100 % until zoomed (pinch, ⌘+ ⌘− ⌘0 ⌘9, the image viewer's), with its name and size under it and a quiet "Open in default app". One that can't be read keeps the card, saying "couldn't read this image" |
| Large file (> 10 MB) | Opens read-only with highlighting off, and says so |

## 8. Keys (all of v0)

| Key | Action | Status |
|---|---|---|
| ⌘T | Today | Built |
| Enter | Newline; continues or ends a list, task or quote (§4.2) | Built |
| Tab / ⇧Tab | Nest / un-nest list item (editor's indent elsewhere) | Built |
| ⌘Q | Quit | Built |
| ⌥⌘[ / ⌥⌘] | Previous / next day with a page | Built |
| ⌘[ / ⌘] | Back / forward | Built |
| ⌘P / Vim `Space Space` | Open a file (§6) | Built |
| ⌘⇧F / Vim `Space /` | Search the text of every file (§6) | Built |
| ⌘O | Open dialog | Built |
| ⌘⇧L | Toggle sidebar | Built |
| ⌃⌘1 / ⌃⌘2 / ⌃⌘3 | Sidebar: Files / Outline / Threads | Built |
| ⌘/ | Styled ↔ raw | Planned |
| F8 / F9 | Focus / typewriter | Planned |
| ⌘F / ⌥⌘F | Find / replace | Planned |
| ⌘= / ⌘- / ⌘0 | Text size bigger / smaller / 16 px (12 to 28, every window, saved as `editor.text_size`) | Built |
| ⌘W | Close window | Built |
| ⌘L / Vim `Space a` | A thread about the selection or the caret's spot, in a card under the line; again where it hung reopens it (`PLAN-threads.md`) | Built |
| ⌘↩ / ⌘. / Esc / ⌘⌫ | In a thread note: send it / stop the answer / back to the page (Esc in the card) / delete the thread (⌘⌫ in the card; its note goes to the Trash) | Built |
| `[[` | List of notes to link; Enter/Tab links one or makes **New note …** (`PLAN-stems.md`) | Built |
| ⌘-click / Vim `gd` | Follow the link under the pointer / caret | Built |
| ⌘N / Vim `Space n` | A new note in `notes/`, named in the picker; a name already taken opens that note. ⌘P offers **New note …** when nothing has the typed name | Built |
| ⌘⇧H / Vim `Space h` | The page's history: moments where writing paused and changes from outside pile or another device, previewed; ↩ restores one as an edit ⌘Z takes back | Built |
| File → Rename… / Move to Trash | Rename the page in its folder (its history follows; day pages keep their date; links to it aren't rewritten) / put it in the Trash and go back | Built |
| Edit → Highlight / right-click | The selection, or the highlight the caret is in, in yellow (`==text==`), green, blue, pink or purple (`<mark style="background: …">`, as Obsidian's Highlightr writes it), or taken away; one edit ⌘Z takes back | Built |
| Right-click | pile's menu where the click landed (drawn by pile, not the system's): a link's commands on a link, Cut / Copy / Paste, the highlight colours as a row of dots, Ask About Selection, Page History. ↑ ↓ ← → move, ↩ chooses, Esc closes; a click or scroll elsewhere only closes it; ⌘ shortcuts close it and run | Built (Mac) |
| ⌃⌘P / View → Private Mode | Every word on screen made up in the same shape, images as mosaics, for showing pile; display only, a new random key each time it's turned on (`PLAN-editor.md` D25) | Built |

Every command is in the menu bar (pile, File, Edit, Go, View, Help) with its key, and Help → Keyboard Shortcuts
lists them from the live keymap. There is no save key and there are no formatting keys (§4.2, §5). Undo, redo,
copy, paste and selection keys are the editor's. Defaults live in the app's key bindings (`crates/pile/src/lib.rs`).
Rebinding is not in v0.

## 9. Acceptance: when v0 is done

All measured on the release build on your Mac, not argued. Where each stands is from `SPIKES.md` (2026-10-09);
nothing here is a measurement of its own.

1. **Launch to caret** in today's page: ≤ 150 ms warm, ≤ 400 ms cold. *Not met:* opening `pile.app` to typing is
   224 ms p50 (181 ms from exec), 20 launches; where it goes and what's next is in `SPIKES.md`.
2. **Keystroke to pixels**: < 16 ms p99 while typing in a 25 KB page with styling on. *Not met as written:* p99
   17.9 ms to painted at 60 Hz, where a frame waits up to 16.7 ms for the display's tick; headless CPU work on a
   25 KB page is p99 4.5 ms.
3. **Idle**: 0 % CPU with a window open and nothing happening; footprint measured and recorded in `SPIKES.md`.
   *Close:* 0.5 % CPU (p50 of 20), 41.6 MB footprint.

   **Measured from day one, two ways** *(Built)*:
   - `scripts/bench.sh [--launch [N]]` runs the benches and fails when one crosses a tripwire in
     `bench/budgets.json` (rough ceilings, not targets; the baseline is `SPIKES.md`):
     - binary size;
     - edit-log record p99, save p50, reopen with 5k edits;
     - headless first render and keystroke-to-frame on a 25 KB page;
     - with `--launch`, `PILE_BENCH` launches: focused launch to typing, steady keystrokes, idle CPU and
       footprint, with a 30 s watchdog.
   - The app records launch marks and samples footprint and CPU every minute into `.pile/perf.jsonl`;
     `pile perf` summarises it. Local only.
   - `--features profiler` adds GPUI's own input-latency and frame histograms.
4. **Never lose writing**: `kill -9` at random moments while typing (scripted, 1,000 runs) never leaves a corrupt
   or empty file. On relaunch, the recovered text is missing at most the last 100 ms of typing. *Pending:* the
   crash cases are covered by `pile-core` tests and a flow test (a crash mid-sentence); the scripted 1,000-run
   test isn't written.
5. **Lossless**:
   - Opening and closing every file in your Obsidian vault and Typora notes without typing writes nothing.
   - A one-character edit changes only that byte range.

   *Pending* (needs Open any file).
6. **IME and emoji**: Japanese input, emoji picker and dictation behave as in TextEdit. *Pending* (`SPIKES.md`
   S1).
7. **Open-with**: Finder, Dock drag and `pile path` all land in the running app within 100 ms. *Routes work*
   (Finder's open and `pile path:line` tried against the installed app, one instance); the 100 ms isn't measured.
8. **The week test**: you write in pile daily for a week, and ask it things, and the friction list is empty or
   every item on it is fixed. *Pending.*
9. **Ask**: the acceptance list in `PLAN-v0-ask.md` §6. *Pending.*
10. **Skills, MCP, sandbox**: the acceptance list in `PLAN-v0-agent-platform.md` §9. *Pending.*

## 10. Build order

| Step | Contents | Done when | Where it stands |
|---|---|---|---|
| **M0 skeleton + spikes** | Workspace (`pile-core` without GPUI, `pile` app; `pile-agent` for Ask), `bench/` + `scripts/bench.sh` + in-app perf log | S1–S4 answered in `docs/SPIKES.md` | Skeleton and perf built; S1 mostly answered; S2–S4 not started |
| — S1 editor for prose | Base `Editor`: soft wrap with a proportional font, the styling layer at keystroke speed, programmatic fold of frontmatter, `fade_out` for focus mode, IME, 25 KB page | All pass, or the gap and its fix are named | Wrap, styling speed, undo, steady caret answered; IME/emoji, `fade_out`, fold open |
| — S2 open routes | Finder/Dock/`pile path` into a running instance; document types in Info.plist | All three routes work | Answered: Launch Services delivers `file://` and `pile://` URLs to the running app or starts it |
| — S3 http | SSE streaming + cancel from a small owned runtime (reqwest) vs `gpui-pre-reqwest-client`; binary size delta | Stream to the UI, cancel within one chunk | Answered without a runtime: blocking `ureq` with macOS TLS on the conversation's own thread; cancel is checked per streamed line and the panel stops at once (`PLAN-v0-ask.md` §3) |
| — S4 sandbox + MCP | `sandbox-exec -p … -D …` on this Mac: deny-default, write root, `(remote ip "localhost:PORT")`, tagged denials seen via `log stream`; `rmcp` client binary-size/startup cost | Every rule behaves as `PLAN-v0-agent-platform.md` §5 assumes | Not started |
| **M1 Write** | §1, §2, §4, §5 for day pages; main window; today/day keys; the edit log and `pile history` reader (`PLAN-v0-edit-log.md`), built and tested before the editor writes its first byte | Acceptance 1–6 on day pages; edit-log tests | Mostly built: day pages, log, writer thread, title bar, styling, writing aids. Open: §4 planned items, day keys, acceptance 1, 2, 4, 6 |
| **M2 Open any file** | §3 windows, §6 ⌘P, §7 routes, sidebar, back/forward | Acceptance 5 and 7 on your real folders | Built (2026-10-09); waiting on use with your folders |
| **M3 Ask** | `PLAN-v0-ask.md`: read-only loop behind `ThreadBackend`, built-in tools, endpoints + onboarding, thread panel, thread files | Ask acceptance 1–6 | First slice built (`PLAN-v0-ask.md` §8); acceptance 1, 2 and 6 not yet measured |
| **M4 Skills, MCP, sandbox** | `PLAN-v0-agent-platform.md` §3–5: skill loader, `rmcp` host + import, Seatbelt profiles + proxy + denial cards, MCP approval card | Platform acceptance 1–7 | Not started |
| **M5 polish** | Use it daily; fix everything on the friction list; tune type, colour and spacing | Acceptance 8 | Not started |

Ask comes before Open any file, by your call.

## Snapshots (backup to a folder)

*(Built.)* pile backs up the whole pile into a folder you choose: an external disk, iCloud Drive, a NAS. Local
first, nothing leaves the Mac unless that folder syncs. Engine in `crates/pile-core/src/backup.rs`, schedule in
`crates/pile/src/backup.rs`.

```
<folder>/<pile folder name>-<first 8 chars of the pile id>/
  objects/<first 2 hex>/<blake3 of the file's bytes>    the file's raw bytes
  snapshots/<UTC YYYYMMDDTHHMMSSZ>.json                one per snapshot; -1, -2 if two land in one second
```

- **Write-once.** Nothing in the folder is ever rewritten or deleted: an object is named by its content and written
  only if it's missing; a manifest is written once under a new name. Both go to a temp file in the same folder,
  are synced, and are renamed into place without replacing anything (`renamex_np(RENAME_EXCL)`). Sync services
  only see new files appear, so there's nothing to conflict on. Objects are synced before the manifest that names
  them, whose `F_FULLFSYNC` flushes the drive's cache: a manifest never names an object that isn't on disk.
- **The pile id** is a ULID in `.pile/pile-id`, made by the first snapshot, so two piles with the same folder name
  can share a backup folder.
- **A manifest** is `{"version":1,"created","host","root","files":[{"path","hash","size","modified"}]}`, files by
  path, paths relative with `/`.
- **What's in it**: every regular file under the pile, hidden ones and `.pile/` included (the edit log, threads and
  settings are history worth keeping). Left out: `.git` folders, `.DS_Store`, `.pile/perf.jsonl`,
  `.pile/backup-cache.json`, pile's in-flight `*.pile-tmp` files, sockets and devices, symlinks (never followed),
  and the backup folder if it's inside the pile. `.gitignore` doesn't apply.
- **Incremental**: `.pile/backup-cache.json` keeps each file's size, modification time and hash; a file whose size
  and time match isn't read again. When no file was added, removed or changed since the latest snapshot, nothing
  is written. A file is read whole and its object is exactly those bytes; pile saves atomically, so a page read
  mid-save is the old or the new one. A file that disappears during the walk is left out.
- **When** (while the app runs and a folder is set): 60 s after launch, every hour, once when the day changes, and
  on quit. A once-a-minute check against the wall clock decides, not a timer set for an hour or for midnight:
  timers count only time the Mac is awake, so the check is what notices a new day or an hour gone within a minute
  of waking. Snapshots run on the background executor, one at a time; the UI thread never waits, except on quit,
  where the snapshot runs after every page has saved its last words (deferred past the other quit handlers) and
  finishes before pile exits.
- **A failure** (the disk isn't connected, the folder is unwritable) is kept in `backup::BackupStatus` for the page
  to show until a snapshot succeeds. A missing folder is never created: that would back up onto the boot disk
  under `/Volumes`.
- **Menu**: pile → Backup Folder… (the system folder picker; saved as `backup.folder` in `.pile/settings.json`,
  then a snapshot) and pile → Back Up Now.
- **Terminal**: `pile snapshots [--from DIR]` lists them, newest first; `pile backup [--to DIR]` takes one;
  `pile restore <name|latest> --to DIR [--from DIR] [PATH...]` restores into DIR, which must not exist or be empty
  (restoring never overwrites anything). PATHs limit it to those files and folders. Every object is checked
  against its hash before it's written, and a mismatch is an error naming the file. A pile that's gone has no id;
  its backups are then found by its folder name.

## 11. To settle together

1. **Where agent files live**: `~/Pile/agent/` (pile's own, in ⌘P), with `~/.agents/skills/` also read
   (`PLAN-v0-agent-platform.md` §3). Settled unless you object.
2. ~~**Fonts**~~: settled 2026-10-12: Iosevka from your xydark theme, one monospaced family (§4.1).
3. The edit log's own questions: tick length, how wall time is recorded, history for files outside `~/Pile`
   (`PLAN-v0-edit-log.md`, open questions).
