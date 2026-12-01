Open pile and today's page is there, the caret at its end. There's nothing to name and no folder to choose: start writing.

## Days

Each day has one page, `days/YYYY-MM-DD.md` in your pile. Its file is made with the first key you type that day, so a day you didn't write leaves nothing behind.

After midnight, the main window moves on to the new day's page once you've stopped typing for a minute, so a sentence isn't split between two days, and says "A new day" when it does. Come back after three hours or more on another day and a window showing a day is on today again. A window showing a note stays on it and offers "Today →" in its title bar. ⌘T goes to today from anywhere.

In the main window, a day's title bar shows its week, with a dot under each day for every page written that day; click a day to open it. ⌥⌘[ and ⌥⌘] go to the previous or next day that has a page.

A day can have pages of its own beside it. On `days/2026-10-14.md`, type `[[.work` and choose it to link `days/2026-10-14.work.md`, a page for that day's work, which the week shows as another dot. `[[.` works the same way on any page.

## Notes

Anything that isn't a day goes in `notes/`. ⌘N asks for a name and makes `notes/<name>.md`; a note that already has the name is offered instead. In ⌘P, typing a name no file has gives a last row, "New note", that makes it.

Type `[[` to link a note. A list of notes appears, the ones changed last first, narrowing as you type: ↓ and ↑ move, ↩ or ⇥ chooses, ⎋ closes. Choosing one writes an ordinary Markdown link with a path from the page, such as `[Ideas](../notes/Ideas.md)`, which any Markdown app can follow. When no note has the name you typed, the last row makes one.

Links written elsewhere work too: `[[Name]]`, `[[Name|label]]` and `[[Name#Heading]]` open the note of that name, and Obsidian's day links, such as `[[Oct 01, 2024]]`, open that day. pile never rewrites them.

With the caret on a link to a note, the note shows in a card under the line. ⌥↩ or ⌘-click opens the link; ⌥⇧↩ or ⌘⇧-click opens it in a new window. Web addresses open in your browser.

File → Rename… renames the note shown. Its history goes with it, and links to its old name stay as they are; day pages keep their date. File → Move to Trash puts the page shown in the Trash.
