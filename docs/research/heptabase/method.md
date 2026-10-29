# The writing method, in pictures

Storyboards for the four items of the writing-method tranche in [README.md](README.md) (items 1–4): **stem a selection**,
**answer → stem**, **connections that say where**, and **peek + insert a link from the picker**, then the whole method
end to end. Made 2026-10-29 so you can judge them by looking rather than by reading specs.

How to read this:

- Every frame is a **mockup**, not a pile build: an HTML page styled with pile's own tokens (dark palette, Iosevka 16 px,
  line height 1.65, 854 px column, 240 px sidebar, the thread card's 6 px corners, the picker's sizes; all taken from
  [`style.rs`](../../../crates/pile/src/style.rs), [`quick_open.rs`](../../../crates/pile/src/quick_open.rs),
  [`pad/thread.rs`](../../../crates/pile/src/pad/thread.rs), [`pad/link_menu.rs`](../../../crates/pile/src/pad/link_menu.rs)
  and [`sidebar.rs`](../../../crates/pile/src/sidebar.rs)), screenshotted in a browser. Spacing is close, not exact.
- The words under each window (the amber number, the keys) are a caption, not part of pile.
- The day is invented: notes from reading Flyvbjerg's *How Big Things Get Done* and a meeting about a library kiosk pilot.
- Sources of the frames: [`method/src/`](method/src/) (`frames.js` holds the content, `render.js` draws a frame,
  `pile.css` the look). To redraw: `python3 -m http.server 8765 -d docs/research/heptabase/method/src`, open
  `http://127.0.0.1:8765/index.html?f=1-1-select` (any frame id), screenshot at 1320 px wide, 2×.

What comes from the plans and what's new here: the gestures are specified in [`PLAN-stems.md`](../../PLAN-stems.md)
S3 (lines 95–107) and S4 (109–118) and in [model.md §3.2–3.4](model.md#32-objects-one-by-one); the thread card is
[`PLAN-threads.md`](../../PLAN-threads.md). Where a frame shows something those don't say, it's listed under
[Choices these mockups make](#choices-these-mockups-make) at the end, so you can say no to it.

---

## The keys, checked against pile's

| Gesture | Mac | Vim | Free today? |
|---|---|---|---|
| Stem the selection | **⌥⌘N** | **`Space n` in Visual mode** | ⌥⌘N: bound nowhere (pile's keys [`lib.rs:148-230`](../../../crates/pile/src/lib.rs#L148-L230), the editor's [`pile-editor/src/keymap.rs`](../../../crates/pile-editor/src/keymap.rs), gpui-base). `Space n` is **already "New note"** ([`pile-vim/src/lib.rs:175-188`](../../../crates/pile-vim/src/lib.rs#L175-L188), opened at [`pad.rs:1546`](../../../crates/pile/src/pad.rs#L1546)), in Normal *and* Visual mode ([`pile-vim/src/lib.rs:1047-1051`](../../../crates/pile-vim/src/lib.rs#L1047-L1051)); `PLAN-stems.md:97` predates that. So: in Visual mode, with lines selected, `Space n` stems them; in Normal mode it stays "New note". Same meaning, "a new note", the selection decides what goes in it |
| Open a linked note | ⌘-click (built) | `gd` (built) | [`pile-vim/src/lib.rs:448`](../../../crates/pile-vim/src/lib.rs#L448); ⌘-click [`pile-editor/src/editor.rs:1630-1634`](../../../crates/pile-editor/src/editor.rs#L1630-L1634) |
| Peek a link | **The caret on it** (built 2026-10-29) | same, in any mode | Decided with Sahil 2026-10-29: no key and no click, as image previews. The caret on a link to a note shows the note under the line; off it, it goes (`crates/pile/src/pad/peek.rs`, `PLAN-stems.md` "Peeking at a link"). ⌥-click and `K` stay free |
| Peek from the picker | **⌥↩** | same | The picker binds ↩ and ⌘↩ ([`quick_open.rs:121-122`](../../../crates/pile/src/quick_open.rs#L121-L122)); its field (gpui-base) binds ↩, ⇧↩, ⌘↩ ([`vendor/gpui-base/src/input/base/state.rs:156-179`](../../../vendor/gpui-base/src/input/base/state.rs#L156-L179)). ⌥↩ is free there. **But in the page ⌥↩ already follows the link** ([`lib.rs:228`](../../../crates/pile/src/lib.rs#L228), and ⌥⇧↩ in a new window, `:229`), so ⌥↩ means "peek" in the picker and "open" in the page. Heptabase has the same split (⌥↩ = side panel in search). See question 4 |
| Insert a link from the picker | **⌘⇧↩** | same | Free in the picker and its field (same lines as above) |
| Connections tab | **⌃⌘4** | **`Space l`** | ⌃⌘1–3 are Files, Outline, Threads ([`lib.rs:184-186`](../../../crates/pile/src/lib.rs#L184-L186)); 4 is free. `l` isn't a leader key ([`pile-vim/src/lib.rs:180-189`](../../../crates/pile-vim/src/lib.rs#L180-L189)) |
| Close a card | Esc | Esc (from Normal) | As the thread card ([`PLAN-threads.md:113`](../../PLAN-threads.md)) |

Found on the way, for S4: `PLAN-stems.md:112` gives **⌃⌘↑** to "go to the parent", but the editor binds ⌃⌘↑ to "move
table row up" ([`pile-editor/src/keymap.rs:343`](../../../crates/pile-editor/src/keymap.rs#L343)). `gp` is free in Vim
(an unknown `g` command, refused today; the test at [`pile-vim/src/lib.rs:3785`](../../../crates/pile-vim/src/lib.rs#L3785)); the Mac key needs another
choice, or the title bar's parent link is enough.

---

## 1. Stem a selection

Select lines in a day, press one key, name the note: the lines move into it and a link takes their place. Or add them to
the end of a note that already exists.

**1.1 · Select.** You select the three lines about planning slowly and building fast: drag, ⇧↓, or Vim `V j j`.
Nothing new on screen.

![1.1](method/1-1-select.png)

**1.2 · ⌥⌘N** (Vim: `Space n` while in Visual mode). A small name field opens at the caret, built like the `[[` list:
it starts with a dot, which means "a note for this day" (`days/2026-10-29.<name>.md`), and lists this day's existing
stems (none yet). Under the list: **Link text**, the words the link will show, suggested from the first selected line,
cut at its first colon: "Plans fail in delivery, not in planning".

![1.2](method/1-2-prompt.png)

**1.3 · Type a name.** You delete the dot and type `Think slow, act fast`: no dot means a lasting note in `notes/`. No
note has that name, so the only row is **New note Think slow, act fast**, with its path. ↩ moves the lines; ⇥ chooses
the row and puts the caret in Link text to change the sentence first; Esc cancels.

![1.3](method/1-3-name.png)

**1.4 · ↩.** The three lines are gone; one bullet with a link to the new note stands in their place, its text the
sentence. The caret stays where you were (on the link, so pile shows its Markdown; anywhere else you see only the blue
text). A notice: "Moved 3 lines to notes/Think slow, act fast.md · gd opens it · ⌘Z puts them back".

![1.4](method/1-4-result.png)

**1.5 · Peek to check.** Put the caret on the link (any mode, Vim too; *built 2026-10-29: caret-driven, no key*): the
new note shows in a card under the line, read-only. Moving the caret off the link closes it; `gd` or ⌘-click goes to
the note.

![1.5](method/1-5-peek.png)

**1.6 · On disk.** Two files touched: the note is written first (a new file with pile's frontmatter and the three lines,
their shared indent removed), then the day (the three lines replaced by one). A crash in between leaves the lines in
both files, never in neither. Nothing points back from the note to the day; storyboard 3 finds that when asked.

![1.6](method/1-6-disk.png)

```diff
 days/2026-10-29.md
 ## Reading: How Big Things Get Done, ch. 3–4

-- Plans fail in delivery, not in planning: make the plan the long part, the build the short one.
-- Pixar storyboards a film about eight times before anyone animates; a drawing is cheap to change.
-- The risk lives in the build, so keep the build window short: think slow, act fast.
+- [Plans fail in delivery, not in planning](<../notes/Think slow, act fast.md>)
 - Reference-class forecasting: ask how long projects like this took, not how long this one should.
```

```markdown
notes/Think slow, act fast.md (new)
---
id: 01JBF3K7Q9X2M4N6P8R0S1T2V3
created: 2026-10-29T10:41:07+00:00
---

- Plans fail in delivery, not in planning: make the plan the long part, the build the short one.
- Pixar storyboards a film about eight times before anyone animates; a drawing is cheap to change.
- The risk lives in the build, so keep the build window short: think slow, act fast.
```

⌘Z (Vim `u`) in the day brings the three lines back; the note keeps its copy, and a notice says so
(`PLAN-stems.md:106-107`: undo across two files is later).

**1.7 · Variant: add to a note you already have.** Select the reference-class line, ⌥⌘N, type `ref`. The existing
**Reference class forecasting** is the first row; **New note ref** is last, as in the `[[` list. ↩ adds the line at the
end of that note.

![1.7](method/1-7-append.png)

**1.8 · On disk.** The note gets a blank line and the moved line at its end; its frontmatter isn't touched. The day
changes in that one line.

![1.8](method/1-8-append-disk.png)

```diff
 notes/Reference class forecasting.md
 - Pick the class (projects like this), get its spread, then adjust for what's special.
+
+- Reference-class forecasting: ask how long projects like this took, not how long this one should.
```

```diff
 days/2026-10-29.md
 - [Plans fail in delivery, not in planning](<../notes/Think slow, act fast.md>)
-- Reference-class forecasting: ask how long projects like this took, not how long this one should.
+- [Reference-class forecasting](<../notes/Reference class forecasting.md>)
```

---

## 2. Answer → stem

The same gesture, on a thread's answer: keep what's useful from a conversation as a note, and leave a link in the
thread where it was.

**2.1 · Select in the card.** On the meeting line "Ask Tom for last year's install times" you started a thread (⌘L,
built) and asked what to ask Tom for. The answer is in the card under the line, blue bars beside the agent's lines,
grey beside yours. You select its three useful bullets, inside the card.

![2.1](method/2-1-answer.png)

**2.2 · ⌥⌘N in the card** (Vim: `Space n`). The same name field. You type `ref`, and the existing note is the first
row. The first bullet wouldn't make a good link, so ⇥ takes you to Link text and you write "What to ask Tom for, so
it's a reference class". ↩.

(A dot-name here would make a stem of the thread, `threads/2026-10-29 1415.<name>.md`, by the same rule as days; for an
answer you'll usually type a plain name.)

![2.2](method/2-2-prompt.png)

**2.3 · Result in the thread.** The three bullets became one link to the note, with a grey bar: it's your edit. The
thread keeps the conversation and points to where its useful part now lives. The agent wrote nothing into your notes;
you moved its text, so "one writer per file" (`PLAN-threads.md:13`) holds.

![2.3](method/2-3-result.png)

**2.4 · The note.** `gd` on the link opens it: the three lines arrived at its end. The blue bars beside them are a
**question, not a plan**: pages show no author bars today. If a move carried each line's author through the edit log,
the bars could stay, so you can see which lines you haven't rewritten in your own words yet. [INFERENCE: S3 would have
to move log attribution with the lines; nothing specifies that.]

![2.4](method/2-4-note.png)

**2.5 · On disk.** Same rules as a day: the note first, then the thread note, one undoable edit there.

![2.5](method/2-5-disk.png)

```diff
 threads/2026-10-29 1415.md
 Ask for every kiosk install in the last two years, not only the smooth ones:

-- The date each was ordered, delivered and working, so you see the spread.
-- What slipped and why: hardware, network, or sign-off.
-- How many sites were in each batch; batches behave differently from one-offs.
+- [What to ask Tom for, so it's a reference class](<../notes/Reference class forecasting.md>)

 Then plan on the middle of that spread, and treat the slow end as the warning.
```

```diff
 notes/Reference class forecasting.md
 - Reference-class forecasting: ask how long projects like this took, not how long this one should.
+
+- The date each was ordered, delivered and working, so you see the spread.
+- What slipped and why: hardware, network, or sign-off.
+- How many sites were in each batch; batches behave differently from one-offs.
```

---

## 3. Connections that say where

For any page, every page that links to it, at the line that links, under the heading it sits in; opening there.

**3.1 · ⌃⌘4** (Vim: `Space l`). In *Reference class forecasting*, the sidebar's new tab. It is labelled **Links**
because "Files · Outline · Threads · Connections" doesn't fit the 240 px sidebar at 12 px (it wrapped onto two rows in
the first draft of this frame). Three groups:

- **Links here · 3**: each row says where (the day, "Thread on Thu 29 Oct 2026 · 14:15", an older day) and the heading
  above the link (`› Reading: How Big…`), then the linking line itself.
- **Links from here**: the links this note makes.
- **Stems**: notes named after this one (none).

Found by searching the folder when the tab opens, as `PLAN-stems.md:36` and `:113-115` require: nothing is stored.
↑↓ move, as in the other tabs ([`sidebar.rs:46-51`](../../../crates/pile/src/sidebar.rs#L46-L51)).

![3.1](method/3-1-connections.png)

**3.2 · ↩ or a click.** The day opens at that line, the caret on it, the line tinted for a moment (the way a text
search hit lands). ⌘[ goes back to the note. The tab now shows the day's own connections: its two links out and its
thread.

![3.2](method/3-2-opened.png)

Nothing on disk changes in this storyboard.

---

## 4. Peek, and insert a link from the picker

Reading a note while writing another, without leaving it; and gathering links into a draft from ⌘P.

**4.1 · The caret on a link** (*built 2026-10-29: caret-driven, no ⌥-click or `K`*). In a draft, *Kiosk pilot plan*,
the linked note shows in a card under the line: its title and path at the top, the note below (read-only, about 12
rows, fading and scrolling inside), the keys that open it at the foot ("gd to open · gD or ⌘⇧-click in a new window"
with Vim). It covers the lines below, as the thread card and the image preview do (the editor can't open space
between lines, `PLAN-threads.md:23-24`). The caret onto another link moves the card there; off every link, it goes.

![4.1](method/4-1-peek.png)

**4.2 · ⌘P, then ⌘⇧↩.** On an empty bullet, ⌘P as today, type `fat`. The picker's footer lists the two new keys:
**⌥↩ peek · ⌘⇧↩ link here**.

![4.2](method/4-2-picker.png)

**4.3 · Result.** The picker closes and `[Fat tails](<Fat tails.md>)` is written at the caret, relative to this note,
its text the note's name. One edit, one ⌘Z.

![4.3](method/4-3-inserted.png)

```diff
 notes/Kiosk pilot plan.md
 - [Plans fail in delivery, not in planning](<Think slow, act fast.md>)
+- [Fat tails](<Fat tails.md>)
```

**4.4 · Variant: ⌥↩ instead.** The note peeks under the caret's line and nothing is written. From the card, ⌘⇧↩ links
it after all; Esc leaves it.

![4.4](method/4-4-picker-peek.png)

---

## 5. The whole method, in six frames

Write in the day → stem what matters → a note collects links → write a draft from it with peeks open.

| | |
|---|---|
| ![5.1](method/5-1-write.png) **5.1 Write in the day.** Reading notes and a meeting as they come; no names, no filing. | ![5.2](method/5-2-stem.png) **5.2 Stem what matters.** Select, ⌥⌘N, name it; the lines move to a note, a one-sentence link stays. A thread's answer stems the same way. |
| ![5.3](method/5-3-again.png) **5.3 Days later, the same idea.** Monday's line about Tom's numbers goes into the note that already exists; Monday keeps a link. | ![5.4](method/5-4-collects.png) **5.4 The note collects.** Its lines came from two days and a thread; the Links tab shows each place. Nobody kept that list. |
| ![5.5](method/5-5-draft.png) **5.5 Start a draft from links.** ⌘N, headings for the outline, ⌘P and ⌘⇧↩ under each to bring in the notes it draws on. | ![5.6](method/5-6-write-from.png) **5.6 Write from it, with peeks open.** Put the caret on a link to read the note under it (built 2026-10-29, caret-driven), write your own paragraph above, delete the link once the paragraph stands alone. ⌘L on a paragraph asks the agent to check it. |

At the end of the week the files are: two day pages that read as short notes with links; `notes/Think slow, act
fast.md`, `notes/Reference class forecasting.md` (lines from two days and a thread); a thread note pointing at the
note; and `notes/Kiosk pilot plan.md`, your own sentences with a few links left. No index, nothing written into any
file except where you typed or stemmed.

---

## Choices these mockups make

Not in the plans; each is drawn above so you can judge it.

1. **Vim key for stemming: `Space n` in Visual mode only.** `Space n` is already "New note"
   ([`pile-vim/src/lib.rs:188`](../../../crates/pile-vim/src/lib.rs#L188)); with a selection it would carry the
   selected lines into the new note.
2. **A Link text line in the name field**, suggested from the first selected line cut at its first `:` `;` or `.`
   (reading-ai.md L2: the sentence goes in the link, the file name stays short). ⇥ chooses the row and edits it; ↩
   accepts the suggestion. In the `[[` list Tab and ↩ both choose (`PLAN-stems.md:74`); here ⇥ goes one step further.
3. **The link keeps the first line's bullet** when the moved lines were list items, so the list stays a list.
   `PLAN-stems.md:99-100` says "on its own line, at the indent the first line had", without saying whether the bullet
   stays.
4. **The Connections tab replaces S4's connections picker** (`PLAN-stems.md:113`: `Space l` / ⌃⌘L opens a picker).
   One place, ⌃⌘4 / `Space l`, labelled **Links** to fit.
5. **The peek card has a header** (name and path), which the thread card doesn't; without it a peek and a thread look
   the same.

## Questions for you

1. **Stem keys:** ⌥⌘N and Visual `Space n` (above), or something else?
2. **⌥⌘N with nothing selected:** the plan inserts only a link at the caret (`PLAN-stems.md:102`). ⌘⇧↩ in the picker
   now does that too. Keep both, or make ⌥⌘N with nothing selected stem the caret's line (one line is the common case,
   frame 1.7)?
3. ~~**Peek: read-only or editable?**~~ Read-only (built 2026-10-29): a file has one writer in pile, and an editable
   peek would be a second. `gd` opens the note to write in it.
4. **⌥↩ means "peek" in the picker but "open the link" in the page** ([`lib.rs:228`](../../../crates/pile/src/lib.rs#L228)).
   Accept the split (Heptabase has it too), or move peek in the picker to another key? And should a keyboard peek
   exist in the page for non-Vim use (⌥⌘↩ is free there; only the find bar uses it,
   [`pad/find.rs:81-82`](../../../crates/pile/src/pad/find.rs#L81-L82))?
5. **Author bars on moved lines** (frame 2.4): worth carrying the agent's authorship into the note?
6. **The S4 parent key** ⌃⌘↑ clashes with table rows (above): drop it, or pick another?
