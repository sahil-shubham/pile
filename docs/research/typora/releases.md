# Typora release-notes research: which editor problems Typora tackled, and how

Source: official "What's New" pages at support.typora.io, the local `Change Log.md`, and the how-to pages. Researched 2026-10-09.

**Caveats**
- Release pages carry no dates. Month/year below are inferred from screenshot filenames inside each page, so they are approximate.
- Quotes are brief and taken from the pages. `[INFERENCE]` marks my own reading, not Typora's.
- The 0.9.x pages are thin, and I only have the 1.0 page's version-number history for the earlier betas.

[v1.14]: https://support.typora.io/What's-New-1.14/
[v1.13]: https://support.typora.io/What's-New-1.13/
[v1.12]: https://support.typora.io/What's-New-1.12/
[v1.11]: https://support.typora.io/What's-New-1.11/
[v1.10]: https://support.typora.io/What's-New-1.10/
[v1.9]: https://support.typora.io/What's-New-1.9/
[v1.8]: https://support.typora.io/What's-New-1.8/
[v1.7]: https://support.typora.io/What's-New-1.7/
[v1.6]: https://support.typora.io/What's-New-1.6/
[v1.5]: https://support.typora.io/What's-New-1.5/
[v1.4]: https://support.typora.io/What's-New-1.4/
[v1.3]: https://support.typora.io/What's-New-1.3/
[v1.2]: https://support.typora.io/What's-New-1.2/
[v1.1]: https://support.typora.io/What's-New-1.1/
[v1.0]: https://support.typora.io/What's-New-1.0/
[v0.11]: https://support.typora.io/What's-New-0.11/
[v0.10]: https://support.typora.io/What's-New-0.10/
[v0.9.98]: https://support.typora.io/What's-New-0.9.98/
[v0.9.90]: https://support.typora.io/What's-New-0.9.90/
[v0.9.84]: https://support.typora.io/What's-New-0.9.84/
[v0.9.80]: https://support.typora.io/What's-New-0.9.80/
[v0.9.73]: https://support.typora.io/What's-New-0.9.73/
[v0.9.71]: https://support.typora.io/What's-New-0.9.71/
[v0.9.66]: https://support.typora.io/What's-New-0.9.66/
[v0.9.63]: https://support.typora.io/What's-New-0.9.63/
[v0.9.61]: https://support.typora.io/What's-New-0.9.61/
[v0.9.59]: https://support.typora.io/What's-New-0.9.59/
[v0.9.58]: https://support.typora.io/What's-New-0.9.58/
[v0.9.54]: https://support.typora.io/What's-New-0.9.54/
[autopair]: https://support.typora.io/Auto-Pair/
[fences]: https://support.typora.io/Code-Fences/
[tables]: https://support.typora.io/Table-Editing/
[outline]: https://support.typora.io/Outline/
[files]: https://support.typora.io/File-Management/
[focus]: https://support.typora.io/Change-Styles-in-Focus-Mode/
[autosave]: https://support.typora.io/Auto-Save/
[vcs]: https://support.typora.io/Version-Control/
[images]: https://support.typora.io/Images/
[links]: https://support.typora.io/Links/
[keys]: https://support.typora.io/Shortcut-Keys/
[tasks]: https://support.typora.io/Task-List/
[changelog]: file:///Applications/Typora.app/Contents/Resources/TypeMark/Docs/Change%20Log.md

---

## 1. Timeline

Dates are approximate (see caveats). "Beta" ended with 1.0. The 0.9.x page titles carry a second number, e.g. 0.9.98 is "0.9.9.36".

| Version | ~Date | Headline editor features |
|---|---|---|
| [0.9.54][v0.9.54] (0.9.9.17) | mid 2018 (screenshots 2018-08) | Inline HTML and HTML blocks render live; CommonMark single line breaks no longer break inline styles; smarter paste of code blocks from web pages |
| [0.9.58][v0.9.58] (0.9.9.18) | Sep 2018 | Bug-fix release: critical data-loss bug pasting text into tables; copy images to custom folder with `${filename}` |
| [0.9.59][v0.9.59] (0.9.9.19) | Oct 2018 | Better typing response and smoother scrolling; Win/Linux spellcheck for more languages; file-tree sorting; notice when entering focus/typewriter mode the first time |
| [0.9.61][v0.9.61] (0.9.9.20) | Jan 2019 | Global search; drag-and-drop file moves; outline filter; file-operation undo |
| [0.9.63][v0.9.63] (0.9.9.21) | Jan 2019 | Open Quickly groups recent files and current folder; "Copy without Theme Styling"; whole outline row clickable |
| [0.9.66][v0.9.66] (0.9.9.23) | early 2019 | Drag file to insert link; IME and text-shortcut compatibility; emoji autocomplete always on |
| [0.9.71][v0.9.71] (0.9.9.25) | spring 2019 | Descending sort; ignore `.git` change events; sync between windows of the same doc; Chinese IME quotes and brackets fix |
| [0.9.73][v0.9.73] (0.9.9.27) | Jul 2019 | New searchable preferences panel; table/image menus; zoom on macOS; Webview to WKWebview |
| [0.9.80][v0.9.80] (0.9.9.30) | late 2019 | Mermaid class/state/pie; Find vs Find Next split; spellcheck fixes for `sub`/`sup`/contractions; faster large paste |
| [0.9.84][v0.9.84] (0.9.9.32) | Feb 2020 | Image upload on all OSes; footnote quick-jump; cursor and key-navigation fixes |
| [0.9.90][v0.9.90] (0.9.9.34) | Jul 2020 | UTF-8 BOM; `[[_TOC_]]`; `id=` anchors; mermaid error messages; typewriter-mode improvement |
| [0.9.98][v0.9.98] (0.9.9.36) | Dec 2020 | Apple Silicon native; theme chosen in preferences with separate light/dark theme; copy image content in editor |
| [0.10][v0.10] beta | Apr 2021 | Full export-config overhaul (PDF header/footer/page options); table Tab adds row; duplicate heading anchors; macOS and Windows/Linux share a version number |
| [0.11][v0.11] beta | Jul 2021 | GFM/CommonMark-aligned tables, fences, `1)` lists; MathJax 3.2; math errors no longer replace the last good render; Open Link / Copy Link Address |
| [1.0][v1.0] | Nov 2021 | Out of beta (paid licence, 3 devices); ARM builds for Win/Linux; welcome panel; "Reduce laggy when using IME"; MathJax 3 `displaylines` option |
| [1.1][v1.1] | Feb 2022 | Copy/cut whole line with no selection; delete-range spec; links open other files at an anchor; hash-suffix image paths |
| [1.2][v1.2] | Mar 2022 | Delete/Move image files; undo of image copy removes the file; much faster with many images (macOS); Reload All Images |
| [1.3][v1.3] | May 2022 | Regex find/replace and match count; copy/move/download all images; auto-move image folder on rename; many selection/caret fixes; less lag with many math expressions |
| [1.4][v1.4] | Aug 2022 | Mixed file/folder sort and sort by creation time; fuzzy Open Quickly matches folders; AMS math numbering; find performance/hang fix; multi-column align in tables |
| [1.5][v1.5] | Dec 2022 | Shift+Tab outdent in code and source mode; Google Docs paste; image export quality; IME fix in code-fence language box |
| [1.6][v1.6] | May 2023 | Files section in prefs; default code language; disable Auto Links; drop-behaviour option; escape `:` to avoid emoji; Windows 7/8 dropped |
| [1.7][v1.7] | Aug 2023 | Pin and remove recent folders; jump to line start/end; Ctrl+A/E and Shift+arrow macOS fixes; Apple Notes paste |
| [1.8][v1.8] | Dec 2023 | GitHub-style alerts; Cmd/Ctrl+wheel zoom; Linux dark-mode auto-detect |
| [1.9][v1.9] | May 2024 | GitLab/GitHub ` ```math ` blocks; CommonMark whitespace in code; new heading-anchor spec; scroll performance on macOS 14 |
| [1.10][v1.10] | Jan 2025 | Alert applied to a paragraph range; fix hang typing on last line of a code block; fix wrong list items toggled |
| [1.11][v1.11] | Jul 2025 | `\(…\)` / `\[…\]` math delimiters; Alt+Up/Down moves paragraph/row; option to disable emoji autocomplete; ChatGPT-math paste |
| [1.12][v1.12] | Sep 2025 | macOS 26 Tahoe styling; "Share" action back; Window Style option removed on macOS 26 |
| [1.13][v1.13] | Apr 2026 | MathJax 4 with `\\` line breaks by default; no restart after Markdown-setting change; better search performance; scroll position kept across source/hybrid switch |
| [1.14][v1.14] | Jul 2026 | Floating editor toolbar; sidebar file filters (hidden/all/glob); file-tree keyboard navigation; macOS style context menu |

---

## 2. Editor problems tackled, grouped by theme

Format: **what users hit → what Typora changed → version and link**.

### 2.1 Live preview and reveal rules (hybrid WYSIWYG)

- **Raw HTML should preview live, not show as source.** [0.9.54][v0.9.54]: "Typora now can render inline HTML just as normal inline Markdown styles" and block-level HTML renders as an HTML Block. Edit mode is entered "when move cursor inside it, or click it non-interactive parts, or use command/ctrl + click". Caveat on that page: `id`, `class` and `data-*` attributes are ignored.
  - [0.9.90][v0.9.90] later added `id` attribute anchors: `<a id="target-1">` because `name` is deprecated in HTML.
- **Line breaks inside inline styles broke formatting.** [0.9.54][v0.9.54]: "Follow CommonMark on Single Line Breaks. Now insert line break won't break the wrapped inline styles".
- **Footnotes were hard to navigate.** [0.9.84][v0.9.84]: a ↩ link is appended after the definition, and Ctrl/Cmd+click on a reference jumps to its definition. [1.3][v1.3]: "Fix live preview in footnote sometime not working fine."
- **Code fences containing backticks needed a zero-width hack.** [0.11][v0.11]: "Previously, typora support this via inserting a zero-with whitespace". Now extra backticks or tildes wrap the block, GFM/CommonMark style.
- **Markdown spec drift.** [0.11][v0.11] aligned with the spec in three places:
  - `1)` parses as an ordered list.
  - GFM tables: leading or trailing pipes are optional, the header and delimiter row cell counts must match, and a table stops at block elements.
  - YAML front matter may end with `...`.
- **Whitespace in inline code.** [1.9][v1.9]: "Follow CommonMark rule to handle whitespace inside code" plus "Fix issue when parsing inline code with whitespaces".
- **Dashes and rules.** [1.3][v1.3]: "Fix parsing rules about hr in lists." [1.11][v1.11]: "Fixed `---` not rendering properly" (in Mermaid).
- **Switching to source mode lost position.**
  - [0.9.90][v0.9.90]: "Fix cursor position not restored when switch between source code mode and hybrid editing mode."
  - [1.13][v1.13]: "View switch between source code mode and hybrid editing mode will preserve scroll position."
  - [1.5][v1.5] and [0.9.63][v0.9.63] improved source mode itself: recognise end of fences, link highlighting, continuing lists on Enter, and a basic context menu on Win/Linux.
- **Autocomplete.**
  - Emoji autocomplete became always-on in [0.9.66][v0.9.66] ("Remove options for emoji autocomplete, it is now enabled by default").
  - [1.6][v1.6] added escaping `:` to avoid unwanted emoji codes.
  - [1.11][v1.11] added an option to disable it.
  - The [shortcut page][keys] notes that on macOS, `Esc` opens inline preview for math and emoji autocomplete.
- **Alerts/callouts.**
  - [1.8][v1.8]: GitHub alerts (`> [!NOTE]`) behind a preference, with the note "this feature may not be supported in all Markdown specs".
  - [1.10][v1.10]: a range of paragraphs can be turned into an alert, same logic as blockquote.
- **Toolbar.** [1.14][v1.14]: "You can now enable the float toolbar from menubar → View → Toolbar or from Settings → Appearance."

### 2.2 Cursor and selection

This is one of the most repeatedly patched areas.

- **Caret jumps.** The same defect class recurs in many pages:
  - [0.9.59][v0.9.59]: "Fixed the annoying bug that caret moves incorrectly when editing inline math".
  - [0.9.63][v0.9.63]: "cursor jump when input block quotes or task lists".
  - [0.9.71][v0.9.71]: "cursor jump when input after emoji, press Shift + Enter or click border area".
  - [0.9.84][v0.9.84]: cursor after toggling inline styles with a shortcut; clicking a task item or refocusing the window; Up/Down around soft breaks and horizontal rules; Shift+arrow at line end.
  - [0.11][v0.11]: "Fix cursor position when editing after emoji."
  - [1.4][v1.4]: "Fix a caret jump issue when typing after inline math."
  - [1.7][v1.7]: "Fix cursor jump after delete after `:emoji:`."
  - [1.8][v1.8]: "Fix cursor misplaced when editing emoji."
  - [1.6][v1.6]: "Fix cursor when typing inside styled links." Same page: "Fix selection range after insert image."
- **Select line/triple-click.** [1.3][v1.3]: "Correct range for triple click", "Correct range for select line when caret is at the beginning of a line", "Fix selection position around html entity". [1.4][v1.4]: "Fix triple click on code block." [0.9.98][v0.9.98]: "Fix triple click in typewriter mode."
- **macOS key bindings.** [1.7][v1.7]: "Add jump to line start / end command in menu bar", "Fix Ctrl + A / E key bindings on macOS", "Fix shift + arrow key on macOS", "Fix shift + down on task lists". Also on that page: "Fix improper behavior when press shift + arrow key then press arrow key on macOS" (changelog wording).
- **Select all with image or styled text at the edges.** [0.9.54][v0.9.54]: "Fix select all not work when first/last element is image or styled text on macOS."
- **Caret around math and video.** [1.3][v1.3]: "Fix jump when user click a video and fix caret movement when using ctrl+right key around math."
- **Range selection side-effects.** [1.5][v1.5]: "Fix select range and make quote will include unselected paragraphs."
- **Delete/select range semantics.** [1.1][v1.1]: "Improve the function for delete block / paragraph and delete line / sentence" with a published spec (/Delete-Range/), and default shortcuts for select range and delete range.
- **Whole-line copy/cut with no selection.**
  - [1.1][v1.1]: Copy with no selection "will do nothing" (was putting an empty string on the clipboard), plus options to copy/cut the whole line "like VS Code".
  - Follow-up bugs: [1.5][v1.5] "Fix cut not save data to clipboard…"; [1.7][v1.7] "Fix app not responsive when do line-wise cut on empty line" and "Fix cut line glitch and slowness on Windows".
- **Move paragraph/row.** [1.11][v1.11]: row moving existed only in tables; now "you can move row or paragraph up and down in lists and all other blocks using Alt + Up/Down keys".
- **Keyboard navigation in lists/trees.** [0.11][v0.11] added Tab/arrow focus in dialogs. [1.14][v1.14] added file-tree keyboard navigation.

### 2.3 Input rules and auto-pair

- **Auto-pair.** The [Auto Pair page][autopair] describes two layers:
  - "Auto pair brackets and quotes", "same behavior as most code editors".
  - "Auto pair common markdown syntax" for `*`, `~`, `` ` ``, `_`, plus `=`, `$`, `^` if highlight, inline math or superscript is on.
  - For `~`, `=` and `^` the closing mark is not inserted automatically. Selecting a word and typing the mark wraps it.
  - Auto-pair bugs patched: [0.9.59][v0.9.59] "Fix incorrect auto pair behavior"; [0.9.66][v0.9.66] "Fix auto pair issue"; [0.9.80][v0.9.80] "Improve auto pair logic for quotes".
- **Smart punctuation.** [0.11][v0.11]: "Smart quote / dashes will not auto convert quotes and dashes in urls and inline codes. When smart quote / dashes are enabled with option 'Convert on Input', users know can use undo to revert back to original quote characters." [0.9.98][v0.9.98]: option to type `---` directly as em dash.
- **Auto links.** [1.6][v1.6]: setting to disable auto-recognised bare URLs and emails, because "other Markdown engines may not support this" ([Links page][links]).
- **Auto-capitalisation.** [1.3][v1.3]: "Do not auto capitalize words after and inside inline math."
- **Text Replacement in code/math.** [0.11][v0.11]: "Fix macOS 'Text Replacement' feature not working in code/math blocks."
- **Backspace/undo undoes auto-applied code language.** [1.6][v1.6]: "You can press Backspace key or Undo to delete auto applied code language."
- **HTML entities.** [0.9.54][v0.9.54] "Support HTML Entity Number"; [1.5][v1.5] "HTML entities are now case sensitive", "Fix html entities may get removed when doing find and replace"; [1.3][v1.3] "Fix search content with html entities may lead to duplicated characters."

### 2.4 Lists and tasks

- **List indent/paste.** [0.9.58][v0.9.58] "Fix paste behavior in lists". [0.9.80][v0.9.80] "Improve lists on Typora". [1.5][v1.5] "Fix indent behavior for multiple list items". [1.7][v1.7] "Better paste lists from Apple Notes". [1.11][v1.11] "Fixed list paste issues in some cases".
- **Toggle list type on selection.** [0.11][v0.11] "Fix issues on toggle list styles." [1.10][v1.10] "Fix select lists items and toggle list type be applied on wrong blocks."
- **Task list.**
  - [1.2][v1.2] added default shortcuts for task list (the [Task List page][tasks] says use Paragraph → Task Status).
  - [1.6][v1.6] "Tasks status cannot be changed from menu bar when task list is under nested lists" fixed.
  - [1.4][v1.4] improved readability of completed tasks in dark themes.
  - [1.7][v1.7] fixed checkbox style on macOS themes.
- **Rendering regressions in lists.**
  - [1.11][v1.11]: "Fixed missing list bullets after 999+ items" (export).
  - [1.13][v1.13]: "Fixed an indentation rendering issue affecting lists and block quotes."
  - [1.14][v1.14]: "Fixed a list rendering regression" and "Fixed list item issues on macOS 27".
- **Enter in source mode.** [1.5][v1.5]: "Fix continuous list when press Enter key in source code mode."
- **Reordering.** [1.11][v1.11]: Alt+Up/Down moves list items.

### 2.5 Tables

- **GFM-compatible and "well-formatted" source.** [0.11][v0.11]: tables made in hybrid mode "generate a well formatted and compatible table source code". Parsing rules follow GFM (see 2.1).
- **Smaller authoring gaps.** [0.10][v0.10]: tables with one row; "Add new table row on Tab key"; "Fix bug that change table alignment may not be saved in source code"; "Fix bug that cannot paste table from some website (like Google Spreadsheet)". The [Table Editing page][tables] documents Cmd/Ctrl+Enter, delete row, resize via tooltip, alignment icons, drag to move rows/columns.
- **Data loss.** [0.9.58][v0.9.58]: "Fix a critical bug that pasting texts into table may cause data lose on switch files." [0.11][v0.11]: "Fix a bug that editing table may not save edited changes".
- **Undo/Return.** [0.9.54][v0.9.54]: "Fix `Return` key and related undo/redo on tables."
- **Scale.** [1.4][v1.4]: "Increase max col count in table edit UI"; "select multiple cols and apply text align… all at once".
- **Copy.** [1.3][v1.3]: "Fix copy table header may include control elements" and table copy carrying unwanted labels.
- **Context menu.** [0.11][v0.11]: "Fix context menu inside tables."
- **Menu actions.** [0.9.73][v0.9.73]: table operations in the Paragraph menu so shortcuts can be assigned.
- **Search.** [1.5][v1.5]: "Fix global search not correctly highlight text in table."
- **Export.** [1.5][v1.5]: unnecessary scroll bar on tables in exported PDF.

### 2.6 Code fences and code blocks

- **Language selection UX.**
  - [0.10][v0.10]: language auto-complete in the fence widget.
  - [1.6][v1.6]: default language and "Last Used" ([Code Fences page][fences]).
  - [1.7][v1.7]: "Fix code language autocomplete when input using ~~~."
  - [1.5][v1.5]: "Fix input in language input of code blocks when using IME."
- **Tab/indent.**
  - [1.5][v1.5]: "Shift + Tab will outdent selected contents in code block and source code mode."
  - [1.6][v1.6]: a setting that switches Shift+Tab between outdent and auto-indent.
  - The page says after 1.5 "by default, Shift + Tab… will indent selected lines" and an option `Use Shift+Tab to auto indent selected code` exists.
- **Code tools.** [1.6][v1.6]: menu and context menu to "copy all code contents" and "auto indent code contents". The [page][fences] adds that Cmd/Ctrl+A in a block selects the whole block.
- **Long lines/line numbers.** The [page][fences] documents `Display line numbers for code fences` and `Auto wrap long lines`, and says "these options will be applied after you restart Typora"; exports always wrap. [1.3][v1.3]: "Fix display issue for code block line number when window resize and export."
- **Hangs.** [1.10][v1.10]: "Fix typing on last line of code block may make the app hangs."
- **Scroll.** [1.2][v1.2]: "Fix some issues relates to unnecessary scroll when code fences is involved." [0.9.54][v0.9.54]: "Fix window will scroll to incorrect position when user input code or math block." [1.5][v1.5]: "Fix wrong scroll on code blocks when clicking global search result."
- **Paste from web/code to code.** [0.9.54][v0.9.54]: "Paste code blocks from webpages more smartly… can detect the highlighted language". [1.7][v1.7]: "Fix indent in code blocks not kept when paste into other web apps on macOS."
- **Language coverage.** Dozens of syntax additions (ABAP, Q, vlang, forth, PEG.js, Modelica, svelte, yara, gas, url, etc.) across 0.9.54, 0.9.71, 0.9.90, 0.9.98, 1.2 to 1.10, plus aliases such as `py`, `docker`, `batch`, `systemverilog`. One bug of note: [1.10][v1.10] "in previous version, `gas` will be treated as alias of assembly incorrectly."
- **Full-block height on fullscreen.** [1.4][v1.4]: "Fix code block height not auto changed when enter or exit fullscreen mode on macOS."

### 2.7 Math

- **Engine upgrades:**
  - MathJax 3.2 in [0.11][v0.11] ("faster and better math rendering").
  - 3.2.2 in [1.4][v1.4].
  - v4 in [1.13][v1.13].
  - MathJax 2.7.5 and mhchem 3.3 earlier in [0.9.61][v0.9.61] and [0.9.63][v0.9.63].
- **Line breaks.** After MathJax 3 dropped the old behaviour, [1.0][v1.0] added an option to "auto apply `displaylines` environment" because "MathJax 3.x does not support auto line break yet". [1.13][v1.13]: "Line breaks are now supported by default — use `\\` to insert a line break", which makes that workaround unnecessary. `[INFERENCE]`
- **Errors while typing.** [0.11][v0.11]: "errors are shown under previous correctly rendered math, making live lecturing go smoothly", instead of replacing the last good render. This is one of the clearest live-preview design decisions in the notes.
- **Caret and update bugs.** [0.9.59][v0.9.59] (caret moves incorrectly in inline math, render not updated); [0.9.71][v0.9.71] ("sometime inline math not get updated", "Use monospace font for source TeX of inline math"); [1.4][v1.4] (caret jump after inline math).
- **Performance.** [1.3][v1.3]: "Reduce laggy when editing file with large set of math expressions."
- **Numbering.** [0.11][v0.11] "Fix several issues about math numbering and references". [1.1][v1.1] "Fix math auto numbering get wrongly numbered labels". [1.4][v1.4] AMS numbering rule ("only certain environments produce numbered equations, as they would be in LaTeX"). [1.6][v1.6]: docx export ignored the setting.
- **Packages.** physics toggle ([1.1][v1.1]); a long list of packages in [0.11][v0.11] (cases, mathtools, xypic, physics, braket…); text-mode macros and `bboldx` in [1.13][v1.13].
- **Interop with other tools.**
  - [1.9][v1.9]: GitLab/GitHub ` ```math ` blocks behind `Code Block Math`.
  - [1.11][v1.11]: `\(…\)` and `\[…\]` delimiters because "ChatGPT or LMS predominantly utilize" them; "Math are kept when paste from text generated by ChatGPT and AI tools."
  - [0.9.54][v0.9.54]: math blocks with pandoc-crossref attributes parse as math.
- **Copy.** [1.1][v1.1]: "Fix `Copy as MathML` for math block"; [1.4][v1.4]: "Add `copy as image` function for math"; [0.9.58][v0.9.58]: Math → Copy as MS Word.
- **Spacing.** [1.4][v1.4]: "Use smaller margin between math block and normal paragraphs."
- **Security.** [1.9][v1.9]: XSS on mermaid and math.
- **Diagrams adjacent to math.** The same pages track Mermaid upgrades (class/state/pie in 0.9.80, up to Venn and Ishikawa in 1.13), mermaid dark theme ([1.8][v1.8]), error messages ([0.9.90][v0.9.90]), `--mermaid-theme` variables ([0.9.98][v0.9.98], [0.10][v0.10]), "copy as image"/save-as-image ([1.3][v1.3], [1.4][v1.4], [1.8][v1.8]), delete diagram ([1.7][v1.7]).

### 2.8 Images, paste and drop

- **Where do pasted images go?** [Images page][images]: Typora "supports pasting image data from the clipboard, after telling Typora where to put those images". Related settings: copy to folder (`typora-copy-images-to`), upload, relative path, `./` prefix, escaped path.
  - [0.9.58][v0.9.58]: copy to custom folder with `${filename}`.
  - [0.9.84][v0.9.84]: upload to uPic, PicGo-Core, PicGo.app, custom commands on all OSes.
  - [1.2][v1.2]: Picsee.
  - [1.6][v1.6]: PicList.
  - [1.10][v1.10]: PicList option applies to all languages.
- **Image file lifecycle.**
  - [1.2][v1.2]: "delete" and "move" image files; "When you undo an image copy operation, newly copied image file will also be discard from local disk."
  - [1.3][v1.3]: Copy/Move All Images, download remote images, and "Auto move image folder" on rename when the folder is tied to `${filename}.assets`.
  - [1.4][v1.4]: rename image; `./` prefix option.
- **Performance with many images.** [1.2][v1.2]: "significantly improved the performance on (newer) macOS when you editing a markdown file contains lots of images" (their sample: 85 images, 72.5 MB).
- **Broken/remote images.** Repeated fixes across [0.9.58][v0.9.58], [0.9.71][v0.9.71], [0.9.73][v0.9.73], [0.9.84][v0.9.84] (auto-reload failed local images on focus), [0.9.90][v0.9.90], [1.1][v1.1] (hash suffixes), [1.2][v1.2] (Reload All Images), [1.6][v1.6] (macOS 13.3 layout), [1.9][v1.9] (Cloudflare-backed and macOS remote images), [1.14][v1.14] (CORS).
- **Paste cleaning.**
  - [1.2][v1.2]: "Strip invisible control characters when paste into Typora."
  - [0.9.80][v0.9.80]: HTML-to-Markdown paste logic improved; "Improve speed when paste large content."
  - [1.5][v1.5]: Google Docs; [1.7][v1.7]: Apple Notes.
  - [1.11][v1.11]: GIF from clipboard, ChatGPT math, WeChat styles.
  - [1.1][v1.1]: Cmd+Option+Shift+V pastes as Markdown source on macOS, like "Paste and Match Style".
  - [1.3][v1.3]: Copy as HTML and Copy without Theme Styling added to the context menu.
  - [0.9.63][v0.9.63]: "Copy without Theme Styling" (semantic tags kept, colour/font dropped).
  - [1.13][v1.13]: Copy as Plain Text.
- **Drop behaviour.** [0.9.66][v0.9.66]: drag to insert file links. [0.9.61][v0.9.61]: sidebar drag to insert links. [1.6][v1.6]: setting for what drop does (open/import vs insert link).
- **Video/media.** [1.11][v1.11]: dropped videos get `controls`; exports drop `referrerPolicy='no-referrer'` by default. [1.4][v1.4]: "Improve performance when md file contains `video` tag". [1.3][v1.3]: `poster`. [1.13][v1.13]: `<track>` respects relative path.
- **Hash/format quirks.** [1.1][v1.1]: `![img](image.png#center)` loads (hash as a CSS hook). [1.10][v1.10]: jiff extension; "Do not escape image url with `http` protocol." [1.5][v1.5]: image `float` in custom CSS; [0.9.71][v0.9.71]: `align` attribute.
- **Alignment.** The [Images page][images]: single-image paragraphs are centre-aligned by default CSS; no native alignment.

### 2.9 Undo/redo

- Relevant notes are sparse:
  - [0.9.54][v0.9.54] table Return undo/redo.
  - [1.2][v1.2] image-copy undo removes the file.
  - [0.9.61][v0.9.61] and [1.3][v1.3] file-operation undo (sidebar rename undo on macOS).
  - [1.6][v1.6] "Backspace or Undo" removes the auto-applied code language.
  - [0.11][v0.11] smart quote undo.
  - [1.4][v1.4] "Fix undo deleted file not displayed in file tree view."
- **No dedicated editor-undo-stack bug appears across the 29 pages.** `[INFERENCE]`: undo is handled as state tied to each feature rather than a separate effort.

### 2.10 Performance with large files / many assets

- [0.9.59][v0.9.59]: "We improved typing response and fix 'lags' in previous versions. Scrolling is now faster and more smooth."
- [0.9.80][v0.9.80]: "Improve speed when paste large content."
- [0.9.73][v0.9.73]: switched `Webview` to `WKWebview`; they note "the speed and memory usage are almost same", the real reason being Apple deprecated Webview and WKWebview has "better support for IME".
- [0.9.71][v0.9.71]: Electron upgrade for Windows/Linux ("for better performance"); "Fix high CPU usage (DOS attack) when rendering large mermaid diagrams".
- [1.2][v1.2] images (macOS). [1.3][v1.3] math. [1.4][v1.4] video tags and find ("prevent hangs").
- [1.8][v1.8]: "Improve performance and stability" (no detail). [1.9][v1.9]: "Improve scroll performance, improve performance on macOS 14." [1.13][v1.13]: "Improved search performance." [0.9.66][v0.9.66] also: "Improve search performance."
- Pattern: wins come from specific heavy elements (images, math, video, mermaid), not general core speedups. `[INFERENCE]`

### 2.11 IME and CJK input

- [0.9.66][v0.9.66]: "Improve compatibility with IMEs and text shortcut."
- [0.9.54][v0.9.54]: "Fix Input bug using Korean IME or Spanish keyboard."
- [0.9.71][v0.9.71]: "Fix bug that user cannot input Chinese quotes and brackets using Chinese IME."
- [0.9.73][v0.9.73]: moved to WKWebview partly for IME.
- [0.9.80][v0.9.80]: Sogou IME compatibility on Windows; PDF export crash with a system IME on macOS. [1.3][v1.3]: "Improve compatibility with sough IME."
- [0.9.98][v0.9.98]: "Improve compatibility with IMEs" listed under both New and Bug Fix.
- [1.0][v1.0]: "Reduce laggy when using IME."
- [1.5][v1.5]: IME in the code-fence language input.
- Related: [0.9.84][v0.9.84] theme CSS files with CJK filenames; [1.10][v1.10] "Fix file contains some emojis are not detected as UTF-8 encode"; [1.2][v1.2], [1.4][v1.4] encoding detection; [1.1][v1.1] "Fix multiple BOM be added when saving files with BOM header"; [0.9.90][v0.9.90] UTF-8 BOM.
- Accessibility-adjacent: macOS dictation fixed in [0.10][v0.10].

### 2.12 Focus mode, typewriter mode, scrolling

- **Surprise.** [0.9.59][v0.9.59] added a first-time notification: "We keep recovering 'bug' reports from users that suddenly the text in Typora will be grey or caret will jump to middle." Users thought the app was broken.
- Typewriter: [0.9.90][v0.9.90] "Improve typewriter mode"; [0.9.98][v0.9.98] "Fix triple click in typewriter mode".
- The [Focus-styles page][focus] lets themes restyle blurred text via `--blur-text-color` and `.on-focus-mode` classes (`md-focus`, `md-focus-container`).
- F8/F9 are the default keys ([Shortcut page][keys]).
- Window state: [0.9.58][v0.9.58] auto-hide menu bars in fullscreen (Win/Linux); [1.10][v1.10] "Fix window fullscreen / maximize state not restored on Typora restart"; [0.9.63][v0.9.63] maximized window not remembered; [1.8][v1.8] window position on multiple monitors.
- Zoom: [0.9.73][v0.9.73] zoom on macOS and pinch magnification; [1.8][v1.8] Cmd/Ctrl+wheel zoom option "when you are in class or making presentation"; [1.11][v1.11] preserve that setting.

### 2.13 File tree, Open Quickly, search

- **Sidebar basics.** [0.9.59][v0.9.59] sort by alphabet/natural/date and remember width. [0.9.61][v0.9.61] global search (Cmd/Ctrl+Shift+F), drag-and-drop moves, confirm dialogs, highlight changed file, undo last operation, duplicate. The [File Management page][files] states only the last one operation is undoable and Windows/Linux delete is not undoable.
- **Open Quickly.**
  - [0.9.63][v0.9.63]: recent files and current-folder files in separate groups.
  - [1.4][v1.4]: fuzzy search also matches folder path.
  - [1.6][v1.6]: "Fix Fuzzy search on quick open panel (macOS)."
  - [0.9.98][v0.9.98]: "Fix issues in Open Quickly".
- **Sorting.** [0.9.71][v0.9.71] descending; [1.4][v1.4] mixed files/folders, sort by creation time, tree and list configured separately; [0.11][v0.11] Windows alphabetical matches Explorer; [1.7][v1.7] and [1.6][v1.6] "sort order not saved after restart" fixed; [1.11][v1.11] "Fix sort naturally button".
- **Watching files.** [0.9.71][v0.9.71]: "Ignore change events for ignorable files (such as .git files)". [0.9.73][v0.9.73]: "Fix file auto reload not working on Windows / Linux." [1.3][v1.3]: tree/list not refreshed after rename/move.
- **File-creation bugs.**
  - [1.0][v1.0]: new file may "result to duplicate files".
  - [1.7][v1.7]: new file used the content of the open file.
  - [1.9][v1.9]: new file no longer needs confirmation after naming.
  - [1.6][v1.6]: create new file in file tree fixed.
- **Find/replace.**
  - [0.9.54][v0.9.54]: search starts at the caret, not document start.
  - [0.9.80][v0.9.80]: `Find` vs `Find Next` split so the selection is not changed.
  - [1.3][v1.3]: regex and match counts, also in file search; replace refreshes images and inline math.
  - [1.4][v1.4]: hang prevention; search results more readable than `==highlight==`; a regex non-capture-group fix.
  - [1.6][v1.6]: "Fix find again after switch docs".
- **Links and anchors across files.** [1.1][v1.1]: create missing target on click; `file.md#header-1` jumps. [0.9.54]/[0.9.90] anchor forms; [0.10][v0.10] duplicate heading anchors (`-1`, `-2`; [Links page][links]); [1.7][v1.7] "Improve open file with anchor locations"; [1.9][v1.9] new anchor spec.
- **Recent folders.** [1.7][v1.7]: pin, delete, and an option to not record recents. [0.9.63][v0.9.63]: Windows JumpList.
- **Files sidebar configuration.** [1.14][v1.14]: "Provide options to show hidden files / folders" and non-markdown files, or a custom glob. Previously the [File Management page][files] said only supported files are shown.
- **Tags.** [Files page][files]: "Typora does not support `#tags` natively", search "#tags" in global search. [1.5][v1.5] adds how `#test` is treated in file summary by Strict Mode.
- **Launch behaviour.** [1.1][v1.1]: nonexistent file via command line creates it; "Reopen closed file on updates".

### 2.14 Outline

- [0.9.2 (from 1.0 page)][v1.0] introduced outline view; [0.9.61][v0.9.61] added filter.
- [0.9.63][v0.9.63]: "Now user can click anywhere in the row, instead of text part only". [0.9.66][v0.9.66]: "Fix click outline will cause content jumping", "unnecessary escape in outline". [1.5][v1.5]: word break for code in outlines.
- [1.7][v1.7] menu item to toggle outline popover on macOS. [1.11][v1.11]: "outline filter panel closed unexpectedly after scroll". [1.13][v1.13]: exported HTML outline click anchoring and editor not scrolling on outline anchor.
- [Outline page][outline]: flat vs collapsible outline, "Highlight Current Header", insert catalog with TOC block, PDF bookmarks, HTML export outline. [0.9.90][v0.9.90] also parses Azure `[[_TOC_]]`. [1.9][v1.9] "Chapter Level in Outline" for EPUB; PDF bookmarks in Adobe Reader fixed.

### 2.15 Themes, typography, width

- [0.9.98][v0.9.98]: theme picker in preferences, separate light/dark themes, `prefers-color-scheme` support in theme CSS, new dark Gothic and Whitey.
- [0.9.59][v0.9.59]: Mojave dark mode. [0.9.73][v0.9.73]: dark scrollbar/inputs. [1.8][v1.8]: Linux dark auto-detect.
- Indent first line of paragraph bugs: [0.9.54][v0.9.54]; [0.9.90][v0.9.90] "No indent for image block"; [1.7][v1.7] macOS ≥13; [1.11][v1.11] mermaid text should not be indented.
- Typography details: [0.9.61][v0.9.61] "more compact table layout"; [1.4][v1.4] smaller math margin; [1.11][v1.11] SF Symbols in built-in themes on macOS; [1.5][v1.5] image `float`.
- Window styles: [0.10][v0.10] classic vs seamless on Big Sur; [1.12][v1.12] removed the option on macOS 26 and made seamless the default; [1.12][v1.12] Tahoe-style icon and menu; [1.13][v1.13] source-mode button, sidebar resize; [1.14][v1.14] context menu to change styles on macOS.
- No "max width" setting is mentioned in the 29 pages. `[INFERENCE]`: width is driven by theme CSS.

### 2.16 Export, import, printing

- [0.10][v0.10]: biggest export overhaul: config panel, re-export, PDF page size/margins/header/footer/metadata/LaTeX/pandoc, HTML outline sidebar/YAML/custom scripts, image width/font size, Word theme, custom pandoc/commands, other Markdown specs.
- Recurring PDF glitches (see section 3).
- Import: [1.1][v1.1] RTF; [1.3][v1.3] keep unicode quote; [1.4][v1.4] docx import on newer pandoc.
- Export notifications: [0.9.61][v0.9.61] in-editor notification after export; [0.11][v0.11] warning if export succeeded with warnings; [0.11][v0.11] Export Setting menu item.
- Export variables: [1.3][v1.3] `${currentFolder}`; [1.7][v1.7] `${outputFolder}` and `${outputFolderName}`; [0.9.90][v0.9.90] `${filename}` and `${filepath}` for upload commands.
- Export-safety: [1.6][v1.6] official Google Fonts CDN in exported HTML; [1.11][v1.11] ZenUML CSS only when needed.

### 2.17 File safety: auto-save, recovery, external changes, security

- **Auto-save and recovery.** The [Auto Save page][autosave] and [Version Control page][vcs]:
  - macOS relies on OS auto-save and Versions (File → Revert To → Browse All Versions).
  - Windows/Linux: autosave every 5 minutes by default (`autoSaveTimer` in `conf.user.json`) and a "Recover Unsaved Drafts" button that finds `{date}-{filename}.md`.
  - No in-app version history on Win/Linux.
  - [0.9.58][v0.9.58]: "Fix save not work if the current user does not have a 'document' folder on Windows."
- **Edit-from-backup warning.** [1.0][v1.0]: "Add warnings when user try to edit file from backup location. (Windows / Linux)"
- **Multi-window sync.** [0.9.71][v0.9.71]: "Improve the logic about data sync between multiple windows for same document."
- **External changes/watcher.** see 2.13.
- **Encoding preservation.** [1.3][v1.3]: "Fix file encode other than UTF-8 not kept when save file." [1.5][v1.5]: error dialog on save-as non UTF-8; [1.1][v1.1] multiple BOM. [0.11][v0.11]: menu item to control whether to append a final newline.
- **Save-detection.** [1.3][v1.3]: "Fix save detection when editing inside code blocks."
- **Security patches** recur nearly every release. Examples: [0.9.58][v0.9.58] iframe local `src`; [0.9.61][v0.9.61] `<img>` XSS; [0.9.80][v0.9.80] mermaid XSS; [1.6][v1.6] CVE-2023-2316/2317; [1.7][v1.7] STAR-2023-0062 and "Disable popups (including alert, confirm and prompt) in iframe and embed"; [1.9][v1.9] mermaid/math XSS. Not strictly editor features, but a live-preview editor that renders HTML and math keeps hitting them.

### 2.18 Accessibility

- Few explicit items.
  - [0.11][v0.11]: "Press Tab or arrow keys to focus buttons on dialog, press Enter to press focused button"; shortcut hints in the Win/Linux context menu.
  - [1.7][v1.7]: larger scrollbar when hovering on Windows/Linux; [1.14][v1.14] file-tree keyboard navigation.
  - [0.9.59][v0.9.59] and [0.9.73][v0.9.73]: dark mode / contrast, [0.9.80][v0.9.80] "higher contrast for search result in Night theme".
  - [1.4][v1.4] readability of completed tasks in dark themes.
  - [0.10][v0.10] dictation on macOS.
- No screen-reader or VoiceOver items appear in any of the 29 pages. `[INFERENCE]`

### 2.19 Keyboard shortcuts and customisation

- **How binding works.** [Shortcut page][keys]: macOS uses System Settings → Keyboard → App Shortcuts matching exact menu names; Windows/Linux edit `conf.user.json`. Shortcuts are tied to menu items, so adding a menu item is how Typora exposes a command. Examples:
  - [0.9.73][v0.9.73]: table operations in the Paragraph menu "so you can assign shortcuts".
  - [0.11][v0.11]: Open Link/Copy Link Address ("can also bind shortcut keys").
  - [1.2][v1.2]: default task-list shortcuts.
  - [1.1][v1.1]: default select/delete-range keys.
  - [1.7][v1.7]: bound "Upload Image" shortcut did not work.
  - [0.9.90][v0.9.90]: "Custom Shortcut Keys" button in prefs pointing to the guide.
- Defaults to note: Cmd+/ source mode, F8/F9 focus/typewriter, Cmd/Ctrl+Shift+O/P Open Quickly, Cmd+Shift+V paste as plain text.
- Nav keys: [0.9.80][v0.9.80] "Improve navigation keys behavior"; [1.7][v1.7] and [1.11][v1.11] (Alt+Up/Down).

---

## 3. Recurring polish (signals of hard areas)

Counts are rough, from reading these pages.

1. **Caret placement after inline atoms** (emoji, inline math, styled links, images, HTML entities): 0.9.59, 0.9.63, 0.9.71, 0.9.84, 0.11, 1.3, 1.4, 1.6, 1.7, 1.8. Hybrid editing with rendered inline objects keeps producing wrong caret positions.
2. **Selection rules** (triple-click, select-line, shift+arrow, select-all with images, selection after replace/insert): 0.9.54, 0.9.80, 0.9.84, 0.9.98, 1.3, 1.4, 1.5, 1.6, 1.7.
3. **IME and composition**: 0.9.54, 0.9.66, 0.9.71, 0.9.73, 0.9.80, 0.9.98, 1.0, 1.3, 1.5. Fixed on a per-IME basis over years.
4. **Paste from outside** (web, Google Docs, Apple Notes, ChatGPT, Sheets, GIFs): 0.9.54, 0.9.58, 0.9.80, 1.2, 1.5, 1.7, 1.11. Also paste into lists and tables.
5. **Lists** (indent, paste, toggle type, nested tasks, regressions): 0.9.58, 0.9.80, 0.10, 0.11, 1.3, 1.5, 1.6, 1.7, 1.10, 1.11, 1.13, 1.14. The newest releases (1.13, 1.14) still have list rendering regressions.
6. **PDF export fidelity** (blank last page, headers/footers, margins, page size, bookmarks, text clipping, dark backgrounds, links): 0.9.80, 0.9.90, 0.9.98, 1.3, 1.4, 1.5, 1.7, 1.9, 1.10, 1.11, 1.13, 1.14.
7. **File sidebar state** (sort persistence, create/rename/move refresh, drag): 0.9.73, 0.11, 1.0, 1.3, 1.4, 1.6, 1.7, 1.11, 1.14.
8. **Math/Mermaid rendering and security** (XSS, DOS, clipping): 0.9.71, 0.9.80, 1.4, 1.6, 1.9, 1.11.
9. **Find/replace correctness** (entities, regex, math/image refresh, hangs): 0.9.54, 0.9.80, 0.9.98, 1.3, 1.4, 1.5, 1.6.
10. **Spellcheck edge cases** (`sub`/`sup`, contractions, abbreviations, learned words, HTML entities): 0.9.80, 0.9.84, 1.3, 1.4.
11. **Anchors and links** (heading slug rules, `+`, `#` in paths, duplicate headings, export anchors): 0.9.80, 0.10, 1.1, 1.5, 1.7, 1.9, 1.10, 1.13.
12. **Platform churn**: moves to WKWebview (0.9.73), Electron upgrades, Apple Silicon (0.9.98), macOS 26/27 (1.12, 1.14), Windows 7 support dropped and brought back (1.5, 1.6), Wayland (1.11).

Take-aways for pile (`[INFERENCE]`):
- The areas that cost Typora the most are the ones where the rendered thing and the raw source coexist: caret, selection, IME.
- Plan for caret mapping across inline atoms and IME composition from day one.
- Treat export/print fidelity as a separate subsystem.

---

## 4. Settings added over time

Names are as written on the pages (preference path where given). "Why" is the stated or evident reason.

| Setting (as named) | Version | Why |
|---|---|---|
| Auto pair brackets and quotes / Auto pair common markdown syntax | earlier betas, documented on [Auto Pair][autopair] | Code-editor-like pairing; extended pairing for Markdown marks |
| Spellcheck default "Auto Detect" | [0.9.59][v0.9.59] | Non-English spellcheck on Win/Linux |
| Notification on entering focus/typewriter mode ("never show again") | [0.9.59][v0.9.59] | Users thought app was broken |
| Reading speed (words/minute) | [0.9.66][v0.9.66], [0.9.73][v0.9.73] | Word count reading time |
| Disable GPU Acceleration (advanced) | [0.9.61][v0.9.61] | Win/Linux launch problems |
| Always show word count; default counting statistic | [0.9.61][v0.9.61] | Quick choice between char/word/line/read-time |
| Allow Magnification (View menu) | [0.9.73][v0.9.73] | Disable pinch zoom |
| Auto escape image URLs when insert | [0.9.73][v0.9.73], [Images][images] | Other engines reject unescaped paths |
| Copy image to custom folder (`typora-copy-images-to`, `typora-root-url` with `${filename}`) | [0.9.58][v0.9.58] | Static-site workflows |
| Image uploader (iPic, uPic, PicGo, custom command, Picsee, PicList) | [0.9.84][v0.9.84], [1.2][v1.2], [1.6][v1.6] | Cross-platform uploading |
| Em dash typed directly | [0.9.98][v0.9.98] | Languages where em dash is common |
| Theme in prefs + separate dark theme | [0.9.98][v0.9.98] | Light/dark switching |
| Convert on Input (smart quotes/dashes) | [0.11][v0.11] | Undo-able conversion |
| Append final newline (menu item) | [0.11][v0.11] | File-ending control |
| Auto apply displaylines environment | [1.0][v1.0] | MathJax 3 line-break breakage |
| Allow physics package to redefine `\div` / enable physics package | [1.0][v1.0], [1.1][v1.1] | Physics macros clash with common commands |
| Copy/cut whole line when no selection | [1.1][v1.1] | IDE-like behaviour |
| Math auto-numbering rules (incl. AMS) | [1.4][v1.4] | Match LaTeX numbering |
| Separate file tree and file list config; group by folder; sort by creation | [1.4][v1.4] | Sidebar flexibility |
| Always add `./` for relative image path | [1.4][v1.4] | VuePress; Typora recommends off |
| Show Shift+Tab as outdent vs auto indent | [1.5][v1.5], [1.6][v1.6], [Code Fences][fences] | Preference conflict in code editing |
| Strict Mode (Markdown parsing) | referenced by [1.5][v1.5] | `#tag` treatment in file summaries |
| Image export quantity | [1.5][v1.5], [1.4][v1.4] | Image quality |
| Files section; default file extension; drop file/folder behaviour | [1.6][v1.6] | Files-related configuration |
| Auto Links on/off (Preferences → Markdown → Syntax Support) | [1.6][v1.6] | Portability |
| Default code language; "Last Used" | [1.6][v1.6] | Faster fences |
| Option not to record recent folders/files | [1.7][v1.7] | Privacy |
| Github Style Alert | [1.8][v1.8] | Optional extension |
| Zoom with mouse wheel + Cmd/Ctrl | [1.8][v1.8], [1.11][v1.11] | Lecture/presentation zoom |
| Use separate theme in dark mode (Linux) | [1.8][v1.8] | Parity |
| New Markdown in Windows Explorer context menu | [1.8][v1.8] | File creation from OS |
| Code Block Math | [1.9][v1.9] | GitLab/GitHub ` ```math ` |
| Chapter Level in Outline (EPUB) | [1.9][v1.9] | TOC depth (default 3) |
| LaTeX delimiters | [1.11][v1.11] (restart) | ChatGPT/LMS compatibility |
| Disable emoji autocomplete on `:` | [1.11][v1.11] | False triggers |
| Send anonymous info default off | [1.13][v1.13] | Privacy for new installs |
| Reload-window button after Markdown setting changes | [1.13][v1.13] | Removes restart requirement |
| Toolbar (View → Toolbar; Settings → Appearance) | [1.14][v1.14] | Floating toolbar |
| Sidebar file filter: hidden files, non-markdown, glob | [1.14][v1.14] | Control over what appears in tree |
| Window Style (removed on macOS 26) | [0.10][v0.10], [1.12][v1.12] | Seamless default on Tahoe |
| `autoSaveTimer` in `conf.user.json` (Win/Linux, default 5 min) | [Auto Save][autosave] | Timer |
| Code fences: Display line numbers, Auto wrap long lines (restart required), Indent size, Shift+Tab behaviour | [Code Fences][fences] | Code readability |
| Outline flat vs collapsible | [Outline][outline] | Navigation style |

Related insights:
- A growing share of settings need a restart (code fences, LaTeX delimiters, Markdown settings before 1.13). 1.13 added a reload button to fix that.
- Many settings exist only to keep compatibility with another Markdown engine (VuePress, GitHub, GitLab, ChatGPT, Pandoc).

---

## Notes on source coverage

- All 29 "What's New" pages returned content. 1.0 to 1.14 and 0.9.x were read in full.
- The local `Change Log.md` stops at 1.0 and only links to 0.11 and 0.10 pages ([changelog][changelog]).
- The 1.4 "Fix undo deleted file…" item appears under both File Management and Bug Fix on that page.
- Not read: /Delete-Range/, /Spellcheck/, /Export/, /Math/ and other pages beyond the 12 requested.
- I did not verify screenshots or video demos.