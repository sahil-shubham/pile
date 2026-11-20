# The Look items (17–21), rendered

Real renders of pile, today's look beside each change from [README.md](README.md) items 17–21 (reasons in
[hands-on.md](hands-on.md) §3, L1, L4, L7–L9, L12). Each change was a throwaway switch in a scratch copy of the code,
drawn by `crates/pile/examples/snapshot.rs` (the real window, rendered off-screen), on a scratch pile made from pages
in `~/Projects/journal` from 24–29 Oct. The text is lightly edited: names taken out, one long paragraph, a link in a
heading, a highlight and an image added. Nothing in the journal or in pile's code was changed. The agent's reply in
the thread card comes from the snapshot's stand-in model, not a real one. Mac only: none of these would look
different enough on the phone to change the decision.

## 17. Headings in ink, not the accent blue (built 2026-10-29)

![Headings: today, ink, ink plus underlined links; light and dark](look/17-headings.png)

Headings are set in the text colour, so size and weight alone mark them. Blue then means only "you can follow
this". The second heading, "Feedback on [pile]", is the open feedback item ("can't tell a heading is a link"): today
the whole heading is blue and the link disappears. With ink headings, only the word "pile" is blue, and it reads as a
link. The third column also underlines links inside headings. I'd stop at the second column: in ink the blue word is
already clear, and the underline only matters if someone can't tell blue from black.

**In code:** `heading: p.accent` → `p.ink` in `Style::markdown_editor`, and the same for `Role::Heading` in
`Style::markdown` (source mode) (`crates/pile/src/style.rs:238`, `:341`). The style test that checks headings are the
accent (`style.rs:541`) changes with it. The underline is one more line in `EditorStyle::text_run` (a link in a
heading line gets an underline, `crates/pile-editor/src/style.rs:267`).

**Trade-off:** the page loses its only colour when there's no link or highlight on screen. It looks quieter in
light mode and plainer in dark mode. The caret stays blue.

**Built (2026-10-29), as the third column:** Sahil chose ink headings with the links underlined. Headings are the
text's colour on the page, in source mode, in a thread's card and in the ⌘P preview, light and dark, Mac and iPhone
(`heading: p.ink`, `Style::markdown`'s heading role). Every link's text is the accent and underlined, in a heading or
not: Markdown links, wiki links, Obsidian day links, bare and `<…>` addresses (`EditorStyle::text_run`; the preview's
link role). A link's syntax and destination, shown while the caret is in it, stay faint and aren't underlined, and
private mode's made-up words keep the look. Tests: `crates/pile/tests/headings.rs` reads the window's pixels.

## 18. The page column capped at about 72 characters

![1600-point window: the column today and capped at 72 characters](look/18-column.png)

In a 1600-point window the column today grows to 120 characters (`COLUMNS`, Typora's steps). Capped at 72
characters and centred, a paragraph that ran across two long lines becomes four short ones, and the page has wide
empty margins.

**In code:** one line in `Pad::column` (`crates/pile/src/pad.rs:1236`): the text width becomes
`min(today's width, 72 × the width of one character)`. Centring is already there.

**Trade-offs:** the cap applies to the default 900-point window too. That window holds about 95 characters a line
today (seen in the 17 renders), so it narrows as well; it isn't just a wide-window change. With a cap,
`COLUMNS` (`style.rs:104`) only matters in small windows. In this quick version the image and any table are capped
too. hands-on L7 suggests letting tables keep the full width, which pile-editor's separate table layout would allow.
Long list items wrap more (see the nested bullet).

## 19. Thread card without border or shadow

![Thread card: today, after with the caret in it, after with pile in the back; light and dark](look/19-thread-card.png)

The card loses its grey border and shadow. It gets a fill one step off the paper (paper with 10 % of the faint grey
on top) and 10 px corners, and shows a thin accent ring only while the caret is in it. It reads as a block of the
page, not a dialog over it.

**In code:** the card's `div` in `render_thread_card` (`crates/pile/src/pad/thread.rs:1214-1218`):
`bg(paper).border_1().border_color(faint).rounded(6).shadow_md()` becomes the fill, `rounded(10)`, and a border that's
the accent when the card's editor has focus and the window is in front, transparent otherwise. The embedded editor
paints its own background (`crates/pile-editor/src/element.rs:356`), so `Pad::editor_style` gives the card's editor the
same fill (`pad.rs:2351`).

**Trade-offs I noticed:**
- In pile the card is only open while the caret is in it: a click in the page closes it (`pad.rs:389`). So "ring only
  when focused" means the ring shows whenever pile is the front window. The unfocused picture is pile behind another
  app's window, the only time you'd see an open card without the ring. You could drop the ring and keep only the fill.
- In dark mode 10 % is barely a step (third column, bottom). Dark probably wants a stronger step, around 14–16 %
  `[INFERENCE]`.
- Without a shadow, the card's top edge relies on the fill alone to separate it from the line it hangs from. It does
  in light mode; in dark mode with no ring it's faint.

## 20. Week strip on a day page (built 2026-10-29)

![Title bar: today, the week strip on Thu 29, stepped back to Wed 28, dark](look/20-week-strip.png)

When the pointer is over the date (forced on for these pictures), the title bar shows Monday to Sunday of that week
instead of the date. Days with a page have a dot, today is blue and bold, and the open day has a grey tint. The third
picture is one ⌥⌘[ back: Wed 28 is tinted and Thu 29 stays blue.

**In code:** `Pad::titlebar` (`pad.rs:2717`) passes a row of seven days to `windows::titlebar` instead of the date
when the page is a day page. That's seven `days/YYYY-MM-DD.md` existence checks (`PileDir::day_page`). Not built in
this quick version: showing it only on hover or while stepping, and clicking a day to go there.

**Trade-offs:** the strip drops the month and year. "Sun 1" is 1 November and nothing says so, and the full date
("Thursday, 29 October 2026") is gone while it shows. Sahil already noticed the year was missing once (journal, 25
Oct). The title bar is also where you drag the window, so a hover trigger would make the strip appear every time you
move the window `[INFERENCE]`. Showing it while stepping, or on a click on the date, avoids that.

**Built (2026-10-29), with Sahil's changes** ("dimmer when I am not hovering, and the dot below the date can be for
the number of notes for that day"): on a day page the title bar always shows the week, dim (muted) until the
pointer is over it, then full strength; the open day in a tinted chip, today bold in the accent even when another
day is open. Under each day a dot per note: its page once it has writing, and its stems (`2026-10-28.work.md`), up
to four, so four dots mean four notes or more. Counted from one listing of `days/` (names only) when a day is shown,
a stem is made, or the window comes forward. Clicking a day opens it; ⌥⌘[ / ⌥⌘] move the chip. Pressing a day
doesn't drag the window; the rest of the bar does. A week across two months names the new one where it starts
(`Sun 1 Nov`); the full date stays the window's title. The iPhone keeps the date: the week fills its top bar edge to
edge with days narrower than a finger, wider still in Menlo, and with no pointer it would never brighten. Code:
`crates/pile/src/pad/week.rs`; tests: `crates/pile/tests/week_strip.rs`.

A stem's name follows the strip, in the labels' colour and on their line ("› work", "› trip › packing" for a
stem's stem; 2026-11-20, after "I anyway wrote it when I was creating it"), so the bar names the note shown: the
chip is its day. Where the strip doesn't fit, the title says both: "Friday, 30 October 2026 › work".

**Second round (2026-10-29), from Sahil using it:** the strip fades between dim and full instead of switching
(150 ms easing out as the pointer arrives, 200 ms easing in and out as it leaves, turned back from wherever it is;
at once with Reduce Motion), and each dot names a note: the page first, then the stems by name with each stem's
stems after it. The open note's dot is the accent and no other; a note past the fourth dot lights the fourth.
Opening a stem (`2026-10-29.work.md`) shows its day's week with that day's chip and the stem's dot lit. Beside it,
back and forward buttons after the window buttons, faded the same way (`crates/pile/src/pad/nav.rs`,
`crates/pile/tests/back_forward.rs`); a window too narrow for the week beside them shows the date.

## 21. Files tab shows "Thu 29 · first line"; Outline falls back to top-level bullets

![Sidebar: Files and Outline, today and after](look/21-files-outline.png)

![The same, close up](look/21-sidebar-closeup.png)

In Files, each day page under `days/` shows as its weekday and date, then its first line, muted. The sidebar becomes
a short summary of the journal. On a page with no headings (Wed 28 here, all bullets), the Outline tab lists the
first line of each top-level bullet instead of "No headings"; ↩ should jump to it the same way it jumps to a heading (same code path; not tried).

**In code:** in `crates/pile/src/sidebar.rs`, the Files row for a `YYYY-MM-DD.md` file draws "day · first line"
instead of the name. The quick version reads the file each time it draws; a real one would reuse the first lines the
⌘P picker already reads. In `Sidebar::set_current`, when `headings(text)` is empty, the outline takes the top-level
list items from the same Markdown parse.

**Trade-offs:**
- The sidebar is narrow: after "Thu 29 ·" only about 20 characters of the first line fit.
- With no month, days from different months look the same. A real pile needs month rows ("October 2026") in
  `days/`.
- Side pages like `2026-10-26.work.md` (the real journal has several) don't match the date pattern, so they keep
  their file names among the dates.
- The quick version leaves `==` marks out of the first line. A real one should show the line as the page does
  (markers hidden).
