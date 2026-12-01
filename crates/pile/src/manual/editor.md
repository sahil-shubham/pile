pile's editor is its own, made for Markdown. Formatting shows as you type, and the marks that make it hide except where the caret is: `**bold**` reads as **bold** until the caret goes into it, and a line stays the same height when its marks show.

## What renders

- Headings, **bold**, *italic*, ~~strikethrough~~, `inline code`, links and bare web addresses.
- Highlights: `==text==` in yellow, and `<mark>` with a colour, as Obsidian's Highlightr writes it, in the nearest of nine colours. Edit → Highlight and the right-click menu add them in yellow, green, blue, pink or purple, and take them away.
- `<sub>`, `<sup>`, `<u>`, `<br>` and `<img>`.
- Lists, numbered lists and tasks, whose boxes you can click, and quotes.
- Code blocks, coloured by their language: shell, Python, Go, JavaScript, Rust, JSON, YAML, C, C++ and many more, with TypeScript read as JavaScript. A block without a language stays plain. View → Line Numbers numbers their lines.
- Tables, as grids: drag a column's border to widen it, and right-click for Reset Column Widths.
- Math: `$…$` in a line, and `$$…$$` and ```` ```math ```` blocks, drawn as KaTeX draws them.
- Images, each under the line that holds it; View → Image Previews → Under the Caret's Line shows only the caret line's. Click an image to see it larger.
- The header pile puts on its own pages stays hidden; anyone else's frontmatter stays in view.

Not yet: Mermaid diagrams, which show as code, and footnotes.

## Writing

↩ starts a new line, and continues a list or a quote. ⇥ and ⇧⇥ nest and un-nest list items, and move between a table's cells. ⌘B, ⌘I, ⌘K (a link, to the address on the clipboard if it holds one) and ⌘1 to ⌘6 (headings) format the selection; the Keys section lists the rest. Pasting a web address over a selection makes it a link; ⌘⇧V pastes plain text. Right-click for a menu of what you can do where you clicked.

Undo goes back as far as 10,000 steps, and ⌘Z also takes back a restore from the page's history.

## The view

- View → Source Mode (⌘/) shows every page as styled source, every mark in view.
- View → Focus Mode (F8) fades everything but the block the caret is in. View → Typewriter Mode (F9) keeps the caret's line in the middle of the window.
- View → Bigger, Smaller and Actual Size (⌘=, ⌘-, ⌘0) set the text size, from 12 to 28 points; 16 is actual size.
- The page is set in one monospaced font, Iosevka if it's installed and Menlo if not. Its column widens with the window, a whole number of characters wide.
- View → Private Mode (⌃⌘P) shows every word as a made-up word of the same shape, and images as mosaics, for showing pile to someone or sharing a screenshot. Only the screen changes: your files, copying, sync and the agent see the real text. The made-up words come from a key made each time the mode is turned on and never kept.

These apply in every window, and pile remembers all but Source Mode and Private Mode.

Files over 10 MB open read-only, without formatting.
