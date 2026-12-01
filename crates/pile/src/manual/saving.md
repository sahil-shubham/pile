There's no Save command, and nothing to lose by quitting.

## How a keystroke is kept

What you type goes into the page's edit log, its history, a tenth of a second at a time. When you pause, and when the window goes behind another, pile writes the page: it flushes the log to the disk first, then writes the new text to a file beside the page, flushes that and renames it over the page. The page on disk is always the old text or the new, never half of each, and the log always holds at least what the page does.

So if pile crashes or is forced to quit, the most you can lose is what you typed in the last tenth of a second. If the power goes, it's at most the last two seconds: while you type without stopping, the log is still flushed every two seconds. Typing never waits for the disk, which is written on a thread of its own.

How pile writes is checked beyond its tests. A model of a save, with the power able to fail between any two steps, is checked in Quint; the real code runs on a simulated disk that loses what a real one can lose; the page's channel to its writer runs under a scheduler that tries the orders its threads could take; and parts of the code are proved with Verus.

If a window can't save when you close it, its text is kept in `.pile/unsaved/`, and the window stays open once to say so. Closing it again lets it go.

## History

Every page has a history, to the keystroke. ⌘⇧H lists its moments, newest first: each stretch of your writing (a pause of two minutes ends one), each change made outside pile and each change from another device, with who made it and how much changed. ↓ goes into the list and shows the page as it was then; ↩ puts that back as one edit, which ⌘Z takes back.

When you pause, the caret's line says who last changed it and when, such as "You, 3 days ago".

From a terminal, `pile history <file>` lists a page's history change by change, and `pile history <file> --at 14:00` prints the page as it was at two today.

## Changes from other apps

pile doesn't watch files. It looks for changes made by other apps when a window comes to the front and before every save, and never writes over a change it didn't make: the change is merged with your writing, and the page says so. If they can't be merged, your version is kept in the page's history (⌘⇧H). A page left open behind other windows shows the change when its window next comes forward.

A copy of a page made in the Finder starts a history of its own.
