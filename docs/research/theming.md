# Theming: a look the agent can change (for discussion)

Sahil, 2026-10-25, after trying the new editor:

> "I don't like how the bullets look, very small. If we want to make this extensible like Typora though, ideally I
> would like the agent to do that. A UI like Arc for choosing the colours would have been nice but there's a lot of
> elements that can be edited here, so in the end it is the agent doing it."

This note is research and a design to discuss. It changes no product code and no plan. Everything was measured or
read on 2026-10-25. Repository citations are `file:line` at `802f99c`. Outside facts have URLs. The throwaway probes
are under `/tmp/theming-probe/`.

## 0. Answer

1. **The bullets were small and pale.** Iosevka's `•` is 0.156 em of ink, which is 2.5 pt at 16 pt. Typora's disc
   measures 5.6 pt across on screen. pile also painted the bullet in `faint`, which is 2.09:1 against the page;
   Typora's is 6.2:1. `802f99c` (today) now draws the bullet as a shape, 0.32 em across (5.0 pt measured). The
   colour is still `faint` (`crates/pile/src/style.rs:355`). §1.
2. **Every product that is easy to theme has a stable set of names to target.** In Typora those names are HTML
   tags under `#write`. In Obsidian they are about 640 documented CSS variables. Zed has about 190 JSON colour keys,
   VS Code 971 colour ids, and Bear about 70 colour slots. pile draws with GPUI, not a DOM, so a real CSS engine
   isn't on offer. The honest equivalent is **named variables, each feeding one field the painter reads.** §2.
3. **pile already has that table: `EditorStyle`.** It has 37 fields, about 60 values per appearance, and pile
   fills them from 9 palette colours and a few sizes (`crates/pile/src/style.rs:323-384`). The sizes and colours of
   about 12 more elements are written into the painting code. Those include the quote bar's 3 px, the checkbox's
   size and corners, the code card's corners, the rule's thickness and the marker gap. §3 lists every element.
4. **Recommended file: `~/Pile/theme.css`, CSS custom properties only.** That means `:root { --paper: …;
   --list-bullet-size: 0.4em; }`, with `@media (prefers-color-scheme: dark)` for dark.
   - It is valid CSS, so the HTML export and a browser read the same file.
   - Models write CSS variables fluently.
   - The reader needs only `cssparser` and `csscolorparser`: +152 KB, 34–59 µs a parse, and every problem reported
     in one pass with line:column.
   - A full CSS subset with selectors through lightningcss costs +3.0 MB, is still an alpha crate, and keeps invalid
     values without a warning.
   - TOML stops at its first error and can't feed the export.
   - §4 judges every option.
5. **The agent gets one skill and three narrow tools**: `theme_get`, `theme_preview` (PNG images) and `theme_write`
   (`~/Pile/theme.css` only). This follows the shape of `export_preview` / `export_write`
   (`e7/export.md:386-396`). I built the loop end to end in a probe: a theme file, read into `EditorStyle`, rendered
   headlessly through pile-editor, light and dark.
   - Cold, one process does it in **60 ms**.
   - Warm, one appearance costs **2 ms restyle + 4–8 ms capture**.
   - The agent saw every mistake I planted, with line:column. §5.
6. **An Arc-like pane is worth building, small and later.** Arc lets you pick a colour or two and derives a 12-slot
   palette for light and dark. pile's version would be an Appearance section in Settings with:
   - paper,
   - accent,
   - the five offered highlight colours,
   - text size,
   - an "Ask the agent…" field.

   It would write the same file, in place. The rest stays with the agent, as Sahil said. §6.
7. **First version** (§7): the reader, 48 variables over fields that already exist (no editor change), reload
   on pile's own writes and on window activation, problems in a notice, the three tools, and the skill. Next, the
   12 drawn-in sizes become fields one by one. The pane comes after the agent path has been used.

## 1. The bullets, measured

| | Ink across | At 16 pt | Colour, contrast to page | Source |
|---|---|---|---|---|
| pile before `802f99c`: Iosevka's `•` glyph at the text size | 0.156 em | 2.5 pt | `faint` #B4AFA6 on #FBFAF7, **2.09:1** (dark 2.54:1) | glyph bbox via fontTools on `~/Library/Fonts/iosevka-regular.ttf` (`bullet` → `periodcentered`, 172..328 of 1000 units); colours `crates/pile/src/style.rs:167-188` |
| pile at `802f99c`: a drawn disc, `bullet_size` 0.32 em | 0.32 em | 4.98 pt (measured, area-equivalent disc) | still `faint` (`style.rs:355`) | `crates/pile-editor/src/style.rs:87-90`, `layout.rs:659-666`, `element.rs:705-716`; headless snapshot of `/tmp/theming-probe/sample.md` |
| Typora Night, WebKit's default `disc` | n/a | **5.6 pt** | text colour, **6.2:1** | `docs/research/typora/shots/e9-rendered.png` (1×), measured |
| Menlo's `•` | 0.29 em | 4.6 pt | | fontTools |
| Helvetica Neue's `•` | 0.216 em | 3.5 pt | | fontTools |

So "very small" had two causes: the glyph was half Typora's size, and it was drawn in the colour pile uses for things
meant to disappear (markers, rules). The size is fixed. The colour is a one-line choice (`list_marker: p.muted` is
4.52:1 light, 5.84:1 dark), and it is exactly the kind of thing a theme should own. The same `list_marker` colour
also outlines the checkbox and colours list numbers and code line numbers (`crates/pile-editor/src/style.rs:85`,
`element.rs:719-721`). In the probe, darkening the bullets darkened the boxes too (§5.4). That coupling is the first
thing a finer theme would split.

## 2. How others do it

Each row lists what a theme is, where it lives, what it can change, and what happens on save. The last column says
what made it extensible. Details and every URL are in §8; the outside research was gathered for this note.

| Product | A theme is | Where | What it can change | Light/dark | Reload, errors | What made it extensible |
|---|---|---|---|---|---|---|
| **Typora** | one `.css` file, plus optional `base.user.css` / `<theme>.user.css` layered after it | `~/Library/Application Support/abnerworks.Typora/themes/` | anything in its WebKit DOM: `#write`, real tags (`h1`, `li`, `blockquote`, `table`), `md-*` classes. 35 variables in its base CSS (`--bg-color`, `--text-color`, `--md-char-color`, `--monospace`, …; night.css overrides 15) | a separate theme per mode (Sahil's: Github, Night) | docs say restart after installing; no validation, only Web Inspector | the editor *is* semantic HTML, so a theme is plain CSS and blog CSS mostly works; `.user.css` patches without forking; 215 themes in the gallery, submitted by pull request |
| **Obsidian** | `theme.css` + `manifest.json`; also loose CSS snippets | `<vault>/.obsidian/themes/`, `.obsidian/snippets/` | 637 documented app variables (`--list-bullet-size`, `--checkbox-size`, `--h1-size`, `--blockquote-border-thickness`, `--code-background`, …) plus any selector | `.theme-light` / `.theme-dark` on `body`; one theme serves both | snippets re-apply on save; no in-app validation; automated review on submission | the UI reads variables, so themes are mostly overrides that survive DOM changes. **Style Settings** turns a YAML block in a CSS comment into a typed settings pane (colour pickers, sliders, toggles): a schema inside the stylesheet |
| **iA Writer** | the editor is fixed; *templates* (HTML/CSS/JS bundles) style preview and export | `.iatemplate` bundles | the editor: font (3), size, line length, 6 highlight colours, light/dark | `night-mode` class in templates | ⇧⌘R reloads a template; Web Inspector | nothing in the editor; only the output is open |
| **Bear** | built-in themes only; internally colour-only JSON with `$ref` aliases (`"cursor color": "$base.accent color"`) | inside the app | about 70 colour slots; typography is a separate setting | per theme | n/a | not extensible to users, but its token design (colours by role, aliases, type kept apart) is clean |
| **Zed** | a JSON theme family `{themes: [{appearance, style}]}` against a published schema; ships as an extension | `~/.config/zed/themes/`, extensions | 147 UI colours, 42 status colours, open syntax captures; **colours only**, fonts are settings | `"theme": {"mode": "system", "light": …, "dark": …}` | the source watches the themes folder and reloads (100 ms debounce), though the docs say next launch; bad JSON only reaches the log | a flat dotted-key namespace with a schema; `theme_overrides` in settings patches any theme |
| **VS Code** | JSON `colors` + `tokenColors` | an extension's `contributes.themes` | 971 workbench colour ids, TextMate scopes, semantic tokens; fonts are settings | `window.autoDetectColorScheme` | `workbench.colorCustomizations` applies live; schema gives completion, hovers and colour pickers | a huge but flat and stable namespace; "Generate Color Theme From Current Settings" turns tweaking into authoring |

What carries over to pile:

1. **Names are the contract.** Typora's contract is HTML and pile has no HTML. Obsidian and Zed show that a named
   variable per role holds up for years and lets themes outlive layout changes.
2. **Colours by role, type and size kept apart.** Zed, VS Code and Bear keep fonts out of the theme. pile already
   does: the text size is per device in `.pile/settings.json` (`crates/pile/src/settings.rs:26-29`).
3. **Live reload on save** made Obsidian's snippets the way people experiment. Zed does it in code even where its
   docs don't promise it.
4. **Errors people can see.** None of the six reports theme errors well: Typora and Obsidian rely on DevTools, and
   Zed writes to a log. An agent can't fix what it can't see, so this is where pile has to be better than all of
   them.
5. **No first-party "describe it and the AI writes the theme" exists** in any of them (searched 2026-10-25). The
   nearest are Warp's theme from a background image and Zed's web Theme Builder. pile would be first, which
   also means no ready skill to copy.

## 3. pile today: every element, what draws it, whether it can change

pile's own tokens are `Style` (`crates/pile/src/style.rs:145-151`):
- `Palette`: 9 colours per appearance (`style.rs:48-68`; light 167-177, dark 178-188);
- `Typography`: one family from `FAMILIES` (`style.rs:97`), a size from `TEXT_SIZES` (`style.rs:90`), line height
  1.65, small and UI sizes (`style.rs:71-86`);
- `Space`: cell, margins, title bar, sidebar (`style.rs:111-130`); `Caret` (`style.rs:135-142`).

`Style::markdown_editor` maps them into pile-editor's `EditorStyle` (`style.rs:323-384`;
`crates/pile-editor/src/style.rs:54-120`). That struct has 37 fields, about 60 values per appearance once arrays are
expanded. A test pins the mapping (`style.rs:537-581`).

"Field" below means the value is already in `EditorStyle` or `Style` and only needs a variable name. "Drawn in" means
it's a literal in the painting code today and needs a field first.

### 3.1 The page (pile-editor)

| Element | Drawn with today | Where | Themable now? | Variable (proposed) |
|---|---|---|---|---|
| Page background | `paper` | `style.rs:343` | field `background` | `--paper` |
| Body text | `ink`, Iosevka, 16 pt, 1.65 | `style.rs:332-336` | fields | `--ink`, `--font-text`, `--line-height` (size stays per device, §4.6) |
| Code font, size | same family and size | `style.rs:333-335` | fields | `--font-monospace`, `--code-size` (em) |
| Headings | `accent`, bold, 2 / 1.5 / 1.25 / 1 / 1 / 1 em, line height 1.4 | `style.rs:327-342` | fields; **one** heading colour, one weight | `--h1-size`…`--h6-size`, `--heading-color`, `--heading-weight`, `--heading-line-height` |
| Heading marker in the gutter | `marker` colour, gap 0.3 em | `style.rs:386-398` | colour yes, gap drawn in | `--marker-color` |
| Revealed markers (`**`, `#`, `>`) | `faint` | `style.rs:344` | field `marker` | `--marker-color` |
| Bold, italic | `FontWeight::BOLD`, italic | `pile-editor/src/style.rs:234-235` | drawn in | (later) `--bold-weight` |
| Strikethrough | `muted`, 1 px line | `pile-editor/src/style.rs:236-239` | colour via `muted`; line drawn in | `--muted` |
| Links, URL text | `accent`; `faint` | `style.rs:345-346` | fields | `--link-color`, `--url-color` |
| Image references | `image` (purple) | `style.rs:347` | field | `--image-color` |
| **Bullets** | drawn disc / ring / square, 0.32 em, `faint` | `pile-editor/src/layout.rs:655-666`, `element.rs:705-716`, `style.rs:355-358` | fields `bullet_size`, `list_marker` | `--list-bullet-size`, `--list-marker-color` |
| Bullet shape per depth | •, ◦, ▪ by depth | `layout.rs:157-159` | drawn in | (later) `--list-bullet-shapes` |
| List numbers | `list_marker`, as written | `layout.rs:2646-2655` | colour shared with bullets | `--list-marker-color` |
| Nesting indent | 4 cells | `style.rs:374-377` | field `indent` | `--list-indent` (in characters) |
| **Checkbox** | outline `list_marker` 1 px, corners 3 px, 0.75 of the text height; checked: filled `link` with a `✓` in the page colour at 0.85 | `layout.rs:649-653`, `element.rs:814-825` | colours only, through other roles | `--checkbox-color`, `--checkbox-border-color`; `--checkbox-size`, `--checkbox-radius` need fields |
| Done task | `muted`, struck | `pile-editor/src/style.rs:225-228` | field `done_task` | `--checklist-done-color` |
| **Quote bar** | `faint`, **3 px**, 2 px in | `element.rs:595-597, 608-610` | colour yes; width drawn in | `--blockquote-border-color`; `--blockquote-border-thickness` needs a field |
| Quote text | `ink` at 78 % | `style.rs:348` | field | `--blockquote-color` |
| **Code card** | `faint` at 22 %, corners **4 px**, padding one cell | `element.rs:580-588`, `style.rs:351, 378` | colour and padding yes; corners drawn in | `--code-background`, `--code-padding`; `--code-radius` needs a field |
| Inline code | the same background, no padding | `pile-editor/src/style.rs:245-251` | shares `code_background` | `--code-background` |
| Code colours | 9 classes per appearance (plain, comment, string, number, keyword, type, function, constant, operator) | `pile-editor/src/highlight.rs:80-104` | field `code_classes` | `--code-comment`, `--code-string`, … (Obsidian's names) |
| Line numbers in code | `list_marker`, the code font | `element.rs:696-697, 719-721` | colour shared with bullets | (later) `--code-line-number-color` |
| **Tables** | rules `faint` 1 px; header `faint` at 12 %, header in the heading weight; cell padding 0.75 × 0.3 cell; scroll thumb 3 px | `element.rs:624-656`, `style.rs:379-384` | colours and padding yes; rule widths drawn in | `--table-border-color`, `--table-header-background`, `--table-cell-padding` |
| Rule (`---`) | `faint`, 1 px | `element.rs:612-616` | colour yes | `--hr-color`; `--hr-thickness` needs a field |
| Frontmatter | `muted`, code font | `pile-editor/src/style.rs:224` | via `muted` | `--muted` |
| **Highlights** | 9 named colours (Highlightr's), 65 % on light paper, 30 % on dark; **5 offered** when highlighting | `pile-markdown/src/colour.rs:47-59`, `crates/pile/src/style.rs:303-314`, `crates/pile/src/highlight.rs:37-43` | field `highlights` | `--highlight-yellow` … `--highlight-grey` |
| Markers on a highlight | lifted to 3:1 against it | `pile-editor/src/style.rs:267-295` (`802f99c`) | computed | (follows) |
| Selection | `accent` at 18 % / 28 % | `style.rs:173, 184` | field | `--selection` |
| Caret | `accent`, 2 px bar, steady; Vim block | `style.rs:211-215, 364-370` | fields | `--caret-color`, `--caret-width` |
| Focus-mode veil | `paper` at 70 % | `style.rs:363` | field | `--focus-veil` |
| Column width | Typora's steps 854 / 964 / 1140 px, scaled with the text | `style.rs:99-108` | drawn in (`Space`, `COLUMNS`) | (later) `--line-width` in characters |
| Top and side margins | 28 / 32 px | `style.rs:204-205` | `Space` | (later) |

### 3.2 pile's own chrome

| Element | Drawn with | Where |
|---|---|---|
| Line ages (the "3 days ago" after a line) | `faint`, small size (12 pt), 1.5 em gap | `crates/pile/src/pad.rs:2745-2784` |
| Thread author bars | agent `accent` at 70 %, yours `muted` at 60 %, pile's quote `faint` | `crates/pile/src/pad/thread.rs:976-1021` |
| A thread's anchor text | `thread` (amber, 26 % / 22 %) | `crates/pile/src/pad/thread.rs:323-335`, `style.rs:64-67` |
| Text pile's meta wrote | `muted` | `crates/pile/src/pad/thread.rs:341-347` |
| Title, notices, sidebar, picker, Settings | the palette (muted 47 uses, faint 39, ink 26, accent 24, paper 18, danger 11, selection 9, image 4, thread 1, counted across `crates/pile/src`) | `agent.rs`, `pad.rs`, `sidebar.rs`, `quick_open.rs`, `settings_page.rs`, … |
| gpui-base's controls (Settings fields) | the palette projected into base's `Theme` | `style.rs:400-421` |
| The highlight menu's swatches | the highlight tints, a hovered one lighter or darker | `crates/pile/src/pad/context.rs:348-360` |
| The touch menu | `ink` at 92 % | `crates/pile/src/pad.rs:2899` |

Chrome reads the palette everywhere and hard-codes nothing but opacities. Theming the 9 palette roles therefore
reaches all of it at once, and a theme doesn't need a variable per chrome element.

## 4. The theme file: options judged

### 4.1 Format

The probes are in `/tmp/theming-probe/cssprobe/`: stripped release binaries reading the same 41-line theme with
mistakes planted in it. A binary that only reads a file is 359 KB; the sizes below are relative to it.

| Option | Size added | Parse | Errors | Feeds the HTML export | Fits a model | Verdict |
|---|---|---|---|---|---|---|
| **A. CSS subset with selectors**, parsed by lightningcss into `EditorStyle` (`li::marker {color}`, `blockquote {border-left: 4px solid}`, `h1 {font-size}`) | **+3.03 MB** (`default-features = false`, 51 crates) | 29 µs | rule-level errors with location; **invalid values become `Property::Unparsed` silently**, even with error recovery (outside research, §8) | yes, as real CSS | best: it's the CSS models write most | **No.** pile would honour a handful of selector × property pairs and ignore the rest: margins, `::before`, cascade, specificity, shorthands. The file would look like a Typora theme and behave like a short list. The export would then render all of it while the editor rendered part, and the two would drift silently. The crate is still 1.0.0-alpha.72. |
| **B. CSS custom properties only** (`:root`, `.theme-light`/`.theme-dark`, `@media (prefers-color-scheme)`), read with cssparser's tokenizer, colours with csscolorparser | **+152 KB** (30 crates) | **34–59 µs** for parse, `var()` resolution and checks | **every problem in one pass with line:column**: unknown names with a suggestion, "not themable yet" with the reason, bad colours, unset `var()`, ignored rules | yes: a browser reads it as is, and pile's export CSS uses the same `var(--…)` | good: Obsidian's model, which models know | **Recommended** |
| **C. TOML token file** (`[light] paper = "#…"`, `[list] bullet-size = 0.32`) | +288 KB (toml + serde) | n/a | excellent messages (`unknown field 'bulet-color', expected 'bullet-size' or 'bullet-color'`, a caret under the key) but **stops at the first error** (serde); measured | no; a second vocabulary beside the export's CSS | good | Second choice. It is the format pile's export profiles use for settings (`e7/export.md:310-311`). One error per round costs the agent a round for each. |
| **D. JSON with a JSON Schema** (Zed, VS Code) | +0 (serde_json is in) | n/a | first error only; no comments | no | good, with the schema | No: as C, minus comments. |
| **E. Rust only** (today) | 0 | 0 | compile errors | no | the agent can't rebuild pile | The baseline. It stays as the defaults the file overrides. |
| **F. A Markdown page with a ```css fence** (for example `~/Pile/theme.md`) | as B | as B | as B | the fence | as B | Judged because it would sync today (sync carries Markdown only, `PLAN-sync.md:413-414`), with history and undo from the edit log. But it makes a style file a document in quick open and search, and the agent can't write pages (read-only, `PLAN-v0-ask.md:58-71`). It is a workaround for a sync gap that is going to close anyway. No. |

The one thing B gives up against A is per-selector freedom. A different colour for `h2` than for `h1` has to be a
variable (`--h2-color`). That is the price of an honest surface. It's also how Obsidian themes are meant to be
written: "use low-specificity selectors…, override variables" (its theme guidelines, §8).

Colours B reads, measured with csscolorparser 0.9: hex (`#rgb`…`#rrggbbaa`), `rgb()`, `hsl()` (both syntaxes),
`hwb()`, `lab()`, `lch()`, `oklab()`, `oklch()` and named colours. It does **not** read `color-mix()`. Deriving
tones ("muted is ink 55 % into paper", §6) needs it, so pile would implement `color-mix(in srgb | oklab, …)` itself
(about 50 lines [INFERENCE]) or use `palette` (MIT/Apache, Oklab/Oklch mixing).

**Names.** The probe tried Obsidian's colour names (`--background-primary`, `--text-normal`) beside pile's
(`--paper`). The planted mistakes showed that mixing vocabularies makes suggestions misfire:
- `--paper` got "did you mean `--h3-size`";
- `--bulet-color` got `--heading-color`, because Obsidian's names for the bullet are inconsistent
  (`--list-marker-color` vs `--list-bullet-size`).

Suggestions by whole-name edit distance were worse still: `--bulet-size` got `--font-size`. Matching by the words
in the name got `--list-bullet-size`. Proposal:
- the colour roles take **pile's palette names**: `--paper --ink --muted --faint --accent --selection --danger
  --image --thread`, already documented by role in `style.rs:46-68`;
- elements take **Obsidian's names where one exists** (`--list-bullet-size`, `--checkbox-size`, `--h1-size`,
  `--blockquote-border-color`, `--code-background`, `--table-border-color`, `--hr-color`), since models know them;
- an alias table (Obsidian's and Typora's names → pile's) is used **only** for "did you mean", never accepted
  silently. Accepted aliases would mean two names for one thing forever.

### 4.2 Where it lives

| Place | For | Against | Verdict |
|---|---|---|---|
| `~/Pile/.pile/theme.css` | hidden; next to `settings.json` | the agent's deny list covers `.pile/` (`crates/pile-agent/src/tools.rs:4-5`); D24 keeps `.pile/` for what happened to a document, not how things look (`PLAN-editor.md:781-783`); the export research ruled it out for profiles for the same reasons (`e7/export.md:329-330`) | No |
| **`~/Pile/theme.css`** | one obvious file; the agent's read tools already reach it; snapshots back it up (`crates/pile-core/src/backup.rs:14`); a theme is about every document, not one, which D24 allows, as export profiles are (`e7/export.md:340-343`) | syncs only once sync carries non-Markdown files ("Not yet: … images and other files in the pile", `PLAN-sync.md:413-414`); until then each device has its own or none | **Recommended** |
| `~/Pile/themes/<name>.css` + the choice in settings | Typora's menu of themes; switching | more to build; Sahil asked for one look the agent shapes, not a gallery | Later, if wanted (§9 question 1) |
| `~/Pile/agent/…` | the agent's folder | the look is Sahil's, not the agent's (`e7/export.md:331-332`) | No; the *skill* goes there |
| `~/Library/Application Support/pile/` | per Mac | invisible to the agent, never syncs | No |

A missing or unreadable file is pile's look, and pile opens either way, as `Settings::load` does
(`crates/pile/src/settings.rs:82-88`).

### 4.3 Reload

pile has no file watcher ("there's no file watcher", `crates/pile/src/pad.rs:404`). `notify` appears in
`Cargo.lock` only through gpui-component and the Linux backend, so pile's Mac build doesn't have it.
1. **pile's own writes** (the agent's `theme_write`, the pane) apply in process at once.
   - The parse takes under 0.1 ms.
   - The restyle bumps the editor's layout epoch (`crates/pile-editor/src/editor.rs:671-674`). The probe measured
     1.8–2.1 ms for restyle and frame on the sample page.
2. **Edits in another editor** are caught two ways.
   - When the window becomes active, the same hook that rechecks images (`pad.rs:402-405`).
   - By statting the file once a second while a window is visible, so editing in Zed beside pile shows on save,
     as Obsidian's snippets do.

   One `stat` a second is nothing [INFERENCE: not measured]. It saves adding a watcher.
3. A file that fails as a whole (unreadable, over the size cap) keeps the last good look. A problem inside the
   file (an unknown name, a bad colour) is reported, and every other variable still applies, as CSS does.

### 4.4 Validation and error reporting

One pass collects everything, each with `line:column`. This is the probe's real output on the agent's theme
(§5.4):

```
7:3: --blockquote-border-thickness is not themable yet: the quote bar is 3 px (pile-editor element.rs:597)
23:5: unknown variable --bulet-color; did you mean --heading-color?
27:1: rule `li::marker` ignored: pile reads variables in :root, .theme-light, .theme-dark and @media (prefers-color-scheme)
```

(The second line is the vocabulary misfire §4.1 fixes with one naming scheme.) Kinds of problem:
- unknown name, with a suggestion;
- known but not themable yet, with what it is today and where;
- a value of the wrong type (`` `notacolour` is not a colour``);
- `var()` not set or circular;
- out of range (clamped; see §4.7);
- a rule pile ignores;
- contrast warnings: ink on paper below 4.5:1, markers and bullets below 3:1, using the same
  `contrast_ratio` / `MIN_MARKER_CONTRAST` `802f99c` added (`crates/pile-editor/src/lib.rs:32`).

The agent gets them in every tool result. A person gets a notice ("theme.css: 3 problems, the first on line 7"),
dismissable, that opens the file.

### 4.5 Light and dark

- `:root { … }` applies to both appearances.
- `@media (prefers-color-scheme: dark) { :root { … } }` overrides it for dark; `light` likewise.
- `.theme-light` / `.theme-dark` are read too, because models trained on Obsidian write them. Both forms cost the
  reader nothing. The `@media` form is the one documented, since it is the one a browser honours in the export
  without a class.
- pile keeps following the window's appearance (`style.rs:521-523`).
- An unset variable falls back to pile's own value **for that appearance**, so a theme that sets only
  `--list-bullet-size` changes nothing else in either mode.

### 4.6 Text size stays a setting

View → Bigger / Smaller writes `editor.text_size` to `.pile/settings.json`, per device (`settings.rs:26-29`,
`style.rs:449-468`), and the phone wants a different size from the Mac. The theme sets sizes in `em` (headings,
bullets, code), relative to that text size, and line height unitless. A theme's `--font-size` is reported as
"the text size is View → Bigger/Smaller, per device". This is the split Zed, VS Code and Bear make.

### 4.7 Safety

A theme of variables runs nothing and fetches nothing.
- `url()`, `@import` and `@font-face` are refused: pile loads no remote content (D24, `PLAN-editor.md:786`) and
  bundles no fonts (`style.rs:95-97`).
- Fonts are installed families, first installed wins, as `FAMILIES` does today.
- The file is capped at 64 KB.
- Values are clamped to what layout survives:
  - text-relative sizes 0.5–4 em;
  - bullet 0.1–1 em;
  - line height 1–3;
  - hairlines 0–8 px.

  Layout's invariants (one line height per kind, `pile-editor/src/style.rs:184-188`) hold for any value in range.
- **Legibility floor.** Ink on paper below 3:1 isn't applied; the last good look stays, with the problem
  reported. Otherwise a theme (or a model's mistake) could make pile unreadable, including the notice that says
  why.
- **A way back.** A View → Default Look toggle ignores the file until it's turned off, without deleting anything.
- Downloaded piles: nothing in a variables-only theme can act, so unlike a Lua filter
  (`e7/export.md:380-382`) it needs no trust prompt.

## 5. How the agent edits it

### 5.1 Skill and tools

pile's agent is read-only by type (`PLAN-v0-ask.md:68-71`), with `note_feedback` as its one narrow write
(`PLAN-v0-ask.md:78-88`). The export design adds `export_preview` / `export_write` the same way
(`e7/export.md:386-396`). The theme follows that shape:

| Tool | Does | Scope |
|---|---|---|
| `theme_get()` | the file's text; its problems; for each appearance, every variable's resolved value and whether it came from the file (with its line) or pile's default; what each variable styles | read-only |
| `theme_preview(css?, page?, appearance = "both", width = 900)` | renders a sample page (or the named page) with `css` (default: the file) and returns PNGs plus the problems and contrast report; writes nothing in the pile | read-only |
| `theme_write(css)` | writes `~/Pile/theme.css` atomically (`pile_core::save::write_atomic`), keeps the previous version for undo, applies it live, returns the problems | that one file; asks once per thread |
| skill `pile-theme` | how pile's look is made; the loop (get → edit → preview both appearances → write); the naming; examples; the guardrails | shipped in `~/Pile/agent/skills/pile-theme/SKILL.md`, loaded when needed (`PLAN-v0-ask.md:54`) |

The variables' list comes from `theme_get`, generated from the same table the reader uses, so it can't drift. The
skill teaches judgment, not the list. Previewing before writing keeps Sahil's window from flashing through
experiments. Writing applies live, so he can watch the page change as the agent works, like Review in Browser for
the export (`e7/export.md:424-425`).

The sample page exercises every element:
- headings 1–3, a paragraph with every inline style and a highlight;
- bullets three deep, tasks open and done, a numbered list;
- a quote, a code block, a table, a rule;
- the five offered highlight colours, an image, a formula.

A real page is optional (`page`), since the agent can already read pages.

### 5.2 The preview path

The repo already renders pile headlessly with Metal: `crates/pile/examples/snapshot.rs` (the whole window) and
`crates/pile-editor/examples/snapshot.rs` (the editor). Measured today:

| Path | Cold process, PNG out | Warm, per appearance |
|---|---|---|
| `pile --example snapshot` (release): the whole window, 900×900 pt | 0.34–0.66 s (5 runs) | n/a |
| probe `/tmp/theming-probe/render` (release): theme.css → `EditorStyle` → pile-editor, light then dark | **0.06 s** (3 runs, both images) | restyle + frame 1.8–2.1 ms, capture 3.6–8.4 ms, PNG 3.3–4.6 ms; headless setup 32–48 ms once |

The catch: GPUI's headless context and `render_to_image` exist only with `test-support`
(`gpui-pre-0.3.9/src/app.rs:68`, `window.rs:2870`; `current_headless_renderer` needs `test-support` or
`bench-support`, `gpui-pre-platform-0.3.9/src/gpui_platform.rs:110`). pile's release build doesn't enable it
(`crates/pile/Cargo.toml:37-39`). The options:

| Option | Cost | Verdict |
|---|---|---|
| A small helper binary in the app bundle, built with `test-support`, that the tool runs (`pile-render --css … --page … --out …`) | a second binary of tens of MB [INFERENCE: the probe is 17 MB unstripped, not LTO'd]; 60 ms a call | **Mac, first version** |
| Expose `render_to_image` in pile's vendored GPUI (pile already patches `gpui-pre-macos`, `Cargo.toml:22-25`) and render an offscreen window in process | a vendor patch to carry; no process | Later, if the helper's size matters |
| Enable `test-support` in the release app | test code in the product | No |

On the iPhone there is no helper process. Until the in-process path exists, the phone's agent gets the problems,
the resolved values and the contrast report, but no image [INFERENCE].

**Cost of looking.** A 900×900 image is about 1,080 tokens (Anthropic: tokens ≈ width × height / 750,
https://academy.claude.com/courses/claude-with-amazon-bedrock/image-support). A round showing both appearances is
about 2.2k tokens of images plus the text. The model's turn costs far more time than the 60 ms render. A model
without image input gets the text parts alone, as `export_preview` plans (`e7/export.md:405`).

### 5.3 Who's allowed to break what

- `theme_write` is the second narrow write after `note_feedback`.
- The permanent read-only test (`PLAN-v0-ask.md:158-161`; `crates/pile-agent/src/tools.rs:569-600`) extends: no
  tool but these two changes a byte; `theme_write` changes only `theme.css` and its kept previous version.
- The previous version is history in `.pile/` ("theme changed by the agent at 21:40"), which D24 allows.
- A menu item, Undo Theme Change, restores it.

### 5.4 The loop, run by hand

The request, as Sahil might give it: *"bullets bigger and darker; make dark mode like my xydark Typora theme."*
xydark is in `~/Documents/xydark-theme/` (read only). It is xypnox's theme, with Iosevka body text,
`--background-color: #0f111a`, `--font-color: #8f93a2`, `--header-color: #eeffff`, `--link-color: #6699cc`,
`--select-text-bg-color: #295080` (`xydark.css`, outside research §8). The probe's theme
(`/tmp/theming-probe/agent-theme.css`), as a model would write a first draft:

```css
:root {
  --list-bullet-size: 0.4em;
  --list-marker-color: var(--text-muted);
  --blockquote-border-thickness: 2px;   /* not themable yet: reported */
  --h2-size: 1.375em;
}
@media (prefers-color-scheme: dark) {
  :root {
    --background-primary: #0f111a;  --text-normal: #8f93a2;  --heading-color: #eeffff;
    --text-accent: #6699cc;  --text-selection: #295080;  --code-background: hsl(229 27% 10%);
    --list-marker-color: var(--text-normal);
    --bulet-color: red;               /* typo: reported */
  }
}
li::marker { color: red; }            /* a selector: reported, ignored */
```

The three problems came back with their lines (§4.4), and both appearances rendered in 60 ms:

| Light: pile at `802f99c` (left), the theme (right); dark below |
|---|
| ![Bullets and tasks, pile's look against the agent's theme, light and dark](theming/bullets-default-vs-agent.png) |

![The agent's dark theme on the whole sample page](theming/agent-theme-dark.png)

What the images show the agent, and what a second round would fix:
- Bullets are larger and in the text's grey. The checkbox outlines darkened with them, because `list_marker` is
  shared (§1). The fix is to split `--checkbox-border-color`.
- The highlights wash out on navy. Pastels at 30 % over #0f111a turn muddy, so dark mode wants its own highlight
  tints. Those are the colours a person tunes by eye (§6).
- Ink on paper is 6.15:1, legible and as quiet as xydark meant.

## 6. An Arc-like colour pane

**What Arc does** (outside research, §8).
- Each Space has a theme: one colour or a gradient, picked by dragging dots on a colour wheel, with **Intensity**
  and **Grain** sliders, and presets.
- From those few picks Arc **derives** a 12-slot palette for both light and dark: background, backgroundExtra,
  three foregrounds, title, subtitle, hover, focus, cutout, minimum and maximum contrast.
- It exposes the derived palette to web pages as `--arc-palette-*` CSS variables.
- The person never touches the 12 slots. That's why it feels good: a few choices, consistent results.

**pile's version.** An *Appearance* section in Settings, beside Sync, Agent, Editor and Backup
(`crates/pile/src/settings_page.rs:565-671`). It holds the few things a person tunes by eye:

| Control | Writes | Why by hand |
|---|---|---|
| Paper: a row of tones per appearance (warm white, cool white, sepia, grey; charcoal, navy, black) and a custom picker | `--paper` in that appearance's block | taste, judged on screen |
| Accent: 8 hues and a custom picker | `--accent` | the one colour that marks links, the caret and headings |
| Highlights: the five offered colours (`highlight.rs:37-43`), each a swatch with a picker, per appearance | `--highlight-<name>` | the probe's dark theme shows they need tuning by eye per appearance |
| Text size: a slider over `TEXT_SIZES` | `editor.text_size`, the same setting as View → Bigger / Smaller | already a setting, per device |
| "Ask the agent to change the look…" | starts a thread with the `pile-theme` skill | everything else: Sahil's "there's a lot of elements" |
| Default Look | the toggle in §4.7 | a way back |

**How it writes.** In place: the reader knows each declaration's position, so the pane replaces only the value's
bytes, or adds one declaration at the end of the right block. Comments and the agent's work stay byte for byte,
in the spirit of pile's minimal edits (I1). gpui-base has a `color_picker` with behaviour and state but no painting
(`docs/research/gpui-base.md:24`), so pile draws its own swatches, as the highlight menu does
(`crates/pile/src/pad/context.rs:243-249`).

**Derivation, Arc's trick, without code.** pile's default theme would state its quiet tones as mixes:
- `--muted: color-mix(in oklab, var(--ink) 55%, var(--paper))`;
- `--selection: color-mix(in srgb, var(--accent) 18%, transparent)`.

Picking a paper or an accent then re-derives everything that follows from it, with no palette code in Rust. It
needs the `color-mix()` support from §4.1.

**Gradient and grain: judged, not for the page.** Arc paints them behind chrome. pile's page is the writing
surface: a gradient under text changes its contrast across the column, and grain is a full-window texture pass.
pile's chrome is a title bar and a sidebar, small enough that a tint (from `--paper`) does what a gradient would.
Not in a first version.

**When.** After the agent path has been used for a while. The pane writes a subset of the file the agent writes, so
it costs little once the reader exists. If it comes first, the file's format gets decided by four controls instead of
by the whole page.

## 7. Recommendation

**The design:** `~/Pile/theme.css` with CSS custom properties only (§4.1 B), read by cssparser and csscolorparser
plus pile's own `color-mix()`. Colour roles take pile's palette names and elements Obsidian's. It reloads on pile's
writes, on window activation and on a one-second stat. Problems carry line:column for the agent and appear as a
notice for Sahil. There is a legibility floor and a Default Look toggle. The agent gets `theme_get`,
`theme_preview` and `theme_write` plus a `pile-theme` skill. The pane comes later, over the same file.

**First version, smallest that is real:**
1. The reader and mapping, in `crates/pile` (pile-editor stays GPUI-only and theme-agnostic, D18): 48
   variables, all over fields `EditorStyle` and `Palette` already have.
   - the 9 palette roles;
   - fonts, line height, heading sizes 1–6, heading colour and weight;
   - `--list-bullet-size`, `--list-marker-color`;
   - the quote's text and bar colours;
   - code background, text and its 8 class colours;
   - table border and header;
   - rule colour;
   - the 9 highlight colours;
   - caret colour and width;
   - selection.
2. Loading at launch, reload as in §4.3, the problems notice, the clamps, the legibility floor, Default Look.
3. The three tools, the helper binary for previews on the Mac, the skill, Undo Theme Change.
4. pile's default look written out as the theme it is, shipped as the skill's reference. An empty `theme.css` is
   that look.

**Next, one field at a time**, each a small editor change and a variable:
- the quote bar's width;
- the checkbox's size, corners and its own colours (splitting `list_marker`);
- the code card's corners;
- the rule's thickness;
- the marker gap;
- bullet shapes per depth;
- the column width in characters;
- the margins.

The export's built-in `pile` profile (`e7/export.md:334-335`) reads the same variables, so an exported page looks
like the editor.

**Test plan.**

| Test | Checks |
|---|---|
| Reader units | every variable in both appearances; `:root` < `.theme-*` / `@media` precedence, later wins; `var()` chains, unset and cycles; every colour syntax; `color-mix()`; clamps; the size cap; refused `url()` / `@import` |
| Problems golden | a fixture theme with one of each mistake gives exactly the expected list, every line:column, **in one pass** |
| Defaults round trip | pile's default theme as a file parses to exactly today's `Style` and `EditorStyle`. The existing mapping test (`style.rs:537-581`) becomes "no file = this file", so the built-in look and the file can't drift |
| One variable, its fields only | set each variable alone and diff the resulting `EditorStyle` against the default: only its fields change (a table test over the reader's own list) |
| Painted result | in pile-editor's harness, assert painted quads as the checkbox test does (`crates/pile-editor/src/tests.rs:463-466`): a theme's `--list-bullet-size: 0.5em` gives a bullet quad 8 px across in its colour; the same for the quote bar, the checkbox and the code card once they're fields |
| Reload flow (headless, `crates/pile/tests`) | write the file, activate the window: the style changes, and the caret, selection and scroll don't; a bad file keeps the last good look and shows the notice; deleting it restores the default; Default Look ignores it |
| Agent's writes | the read-only test extended: only `note_feedback` and `theme_write` write, the latter only `theme.css` and its previous version; scope (symlinks, `..`, size); `theme_preview` writes nothing in the pile |
| Pane edits | changing the accent rewrites only that value's bytes (the file's diff is the value); comments and unrelated declarations are byte-identical |
| Agent eval (by hand, real model) | five requests: "bigger bullets", "dark mode like xydark", "sepia paper", "calmer highlights in dark", "make it feel like Typora's GitHub theme". Count rounds and problems per round, and judge the final images in both appearances |

## 8. Outside facts and sources

Gathered 2026-10-25.

**Typora**
- Themes, folder, the `.user.css` layering and load order: https://support.typora.io/About-Themes/,
  https://support.typora.io/Add-Custom-CSS/
- Selectors, `mdtype`, the documented variables ("may change in future"):
  https://theme.typora.io/doc/Write-Custom-Theme/
- Lists and tasks: https://support.typora.io/List-Style/, https://support.typora.io/Task-List/
- Debugging with Web Inspector: https://support.typora.io/Debug-Themes/
- 215 gallery themes, submitted by pull request: https://github.com/typora/typora-theme-gallery
- Local install:
  - `/Applications/Typora.app/Contents/Resources/TypeMark/style/` and
    `~/Library/Application Support/abnerworks.Typora/themes/` (built-ins only);
  - 35 variables in `base.css` and `base-control.css`, 15 overridden by `night.css`;
  - Night's checkbox is 0.875rem with a √ at 0.625rem (`night.css:439-466`);
  - bullets are WebKit's default disc. Also `docs/research/typora/style.md:228-286`.
- xydark (xypnox's, https://github.com/xypnox/xydark-typora; Sahil's copy `~/Documents/xydark-theme/`):
  - `xylight.css:3-33` variables;
  - Iosevka body, Fira Sans headings;
  - native bullets and checkboxes.

**Obsidian**
- Themes and manifest: https://docs.obsidian.md/Themes/App+themes/Build+a+theme
- Snippets, applied on save: https://help.obsidian.md/snippets
- Variables:
  - 637 for the app, counted in https://github.com/obsidianmd/obsidian-developer-docs at `1c26772`;
  - `--list-bullet-size` in `en/Reference/CSS variables/Editor/List.md:20`;
  - `--checkbox-size` in `Components/Checkbox.md:11`.
- Guidelines: https://docs.obsidian.md/Themes/App+themes/Theme+guidelines
- Submission review: https://docs.obsidian.md/Themes/App+themes/Submit+your+theme
- The legacy registry lists 943 themes:
  https://github.com/obsidianmd/obsidian-releases/blob/master/community-css-themes.json
- Style Settings, the `@settings` YAML in a CSS comment with typed controls:
  https://github.com/mgmeyers/obsidian-style-settings

**iA Writer**
- Editor settings: https://ia.net/writer/support/basics/settings/settings-mac
- Templates: https://ia.net/writer/support/preview/custom-templates and
  https://github.com/iainc/iA-Writer-Templates

**Bear**
- Themes: https://bear.app/faq/about-free-and-pro-themes-in-bear/
- Typography: https://bear.app/faq/typography-options/
- "Bear does consider only colors": https://community.bear.app/t/modifying-sidebar-font-size/12971

**Zed**
- Docs: https://zed.dev/docs/themes, https://zed.dev/docs/extensions/themes
- Schema: https://zed.dev/schema/themes/v0.2.0.json
- Keys counted in `crates/settings_content/src/theme.rs`: https://github.com/zed-industries/zed
- The theme watcher in `crates/zed/src/main.rs` (`watch_themes`, 100 ms debounce)
- `load_user_theme` logs errors: `crates/theme_settings/src/theme_settings.rs`

**VS Code**
- Colour themes and live customisations: https://code.visualstudio.com/api/extension-guides/color-theme
- 971 ids: https://code.visualstudio.com/api/references/theme-color
- Contribution point: https://code.visualstudio.com/api/references/contribution-points#contributes.themes
- Inspect tokens: https://code.visualstudio.com/api/language-extensions/syntax-highlight-guide

**Arc**
- https://start.arc.net/paint-the-internet
- 2022 release notes (Space Themes V2, Intensity, Graininess):
  https://web.archive.org/web/20260731074354/https://resources.arc.net/hc/en-us/articles/20498417809815-Arc-for-macOS-2022-Release-Notes
- Boosts' colour wheel:
  https://web.archive.org/web/20260910041156/https://resources.arc.net/hc/en-us/articles/19212718608151-Boosts-Customize-Any-Website
- Stored model and the derived 12-slot palette, community reverse-engineered: https://github.com/neurokitti/Arc_API
- `--arc-palette-*` variables: https://ginger.wtf/posts/creating-a-theme-using-arc/
- Unverified: the maximum number of gradient points.

**Other theme makers**
- Raycast: https://manual.raycast.com/themes.md
- Warp: https://docs.warp.dev/terminal/appearance/custom-themes.md (a watched folder; a theme from an image)

**Rust crates**
- cssparser (MPL-2.0; `SourceLocation` 0-based lines): https://crates.io/crates/cssparser
- lightningcss (MPL-2.0, 1.0.0-alpha.72; `Unparsed` without warning, probed): https://crates.io/crates/lightningcss
- csscolorparser (MIT/Apache; no `color-mix`): https://crates.io/crates/csscolorparser
- palette (MIT/Apache; Oklab/Oklch mixing): https://crates.io/crates/palette

## 9. Questions for Sahil

1. One theme that the agent and the pane shape, or several to switch between (Typora's Themes menu, `themes/`)?
2. Colour roles by pile's names (`--paper`, `--ink`) or Obsidian's (`--background-primary`, `--text-normal`)? The
   proposal is pile's for roles and Obsidian's for elements, with Obsidian's as suggestions only.
3. Should the agent's `theme_write` apply live and undoably (proposed), or show a preview you accept first?
4. The pane after the agent path (proposed) or first?
5. Bullets: `802f99c` fixed their size; should their default colour move from `faint` (2.09:1) to `muted`
   (4.52:1) now, independent of theming?
6. Should the HTML export's built-in `pile` look read the same `theme.css`, so an export matches the editor?

## 10. Files

- `docs/research/theming/bullets-default-vs-agent.png`, `agent-theme-dark.png`: the probe's renders.
- Throwaway probes in `/tmp/theming-probe/`:
  - `sample.md`, the page;
  - `agent-theme.css`, the theme of §5.4;
  - `cssprobe/{light,heavy,tomlp,base}`, the format probes of §4.1;
  - `render/`, theme → `EditorStyle` → PNG against a clean copy of `802f99c`;
  - `/tmp/theming-ft/bullets.py`, the glyph measurements.
