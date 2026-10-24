# E7 export: generating HTML (and PDF) with control (D27)

Sahil (2026-10-24): size counts, "but even for html we should be thinking this way. Because I would want a bunch of
control on how that gets generated and maybe the agent might be able to help with it." This note compares the ways
pile could generate its HTML export, designs what a user or the agent can change, and proposes one pipeline for
HTML and PDF. The PDF engines themselves are compared in `pdf.md` (same inputs).

Measured 2026-10-24/25 on the Mac (Apple M4, 10 cores). The probes live in `/tmp/e7-export`; nothing in the workspace
was built or changed. **Load caveat:** many agents were building while this ran, and the load average was 100–220
for my runs and 660–770 for the Typst/Pandoc and scripting runs. Treat every millisecond figure as an upper bound,
comparable only within its own table. `/tmp/e7-export/run/bench.sh` reruns the generator timings one after another
on an idle machine. Anything I didn't observe is marked [INFERENCE].

## 0. Answer

1. **Generate the HTML from pile's own parse, not from pulldown-cmark's HTML writer.** pile-markdown's `Syntax` (top
   blocks, then nodes and spans with byte ranges) becomes a small **export tree**: 9 block kinds and 14 inline kinds,
   serialisable. pile's own Rust code then writes the HTML from the tree. This is the only option that exports
   exactly what the editor shows:
   - frontmatter is hidden;
   - the HTML subset is drawn and any other HTML shows as source;
   - Typora's `$` rule holds, and e-mail addresses are links;
   - pandoc's dash-run widths become `<colgroup>`;
   - `![[x.png|200]]` keeps its width;
   - `<img>` tags are embedded.

   The probe's renderer is about 1,100 lines. Parse plus tree takes 0.3–0.4 ms on the long page. The rest of an export
   is RaTeX SVG and syntect, which every option pays.
2. **Control comes from export profiles: plain folders in the pile, `~/Pile/export/<name>/`.** Every file is
   optional, and a missing file falls back to pile's own:

   | File | What it controls |
   |---|---|
   | `style.css` | the look, `@media print`, and the PDF's page setup (`@page`) |
   | `profile.toml` | settings, declarative transforms, template variables |
   | `templates/page.html` | the page shell |
   | `templates/blocks/<kind>.html` | per-block overrides |

   With no profile you get pile's look.
3. **Templates are minijinja (Jinja2's syntax); transforms are data, not code.**
   - **minijinja** costs +1.0–1.1 MB. It has no file access beyond the profile's `templates/`, and its fuel and
     recursion limits worked against every escape tried (§3.5).
   - **Transforms** are declarative settings in `profile.toml`: 2–32 µs, and nothing runs.
   - **Sandboxed Lua** (mlua, Lua 5.4) is the measured escape hatch if declarative settings ever aren't enough:
     +0.9 MB, and every escape attempt failed. It's not needed now.
4. **The agent gets two narrow tools and one skill.**
   - `export_preview` is read-only. It renders a page with a profile and returns a PNG of the result plus any
     template errors (file:line).
   - `export_write` can only write text files under `~/Pile/export/`.
   - A pile-shipped `pile-export` skill documents the tree, the CSS classes, and the variables and settings a
     profile can use.

   One round of the loop costs 4–15 ms to render (117–218 ms on the 228-formula page) plus 50–170 ms to snapshot. I
   ran the loop by hand on a client profile (§4).
5. **One pipeline for HTML and PDF: the profile's HTML+CSS is the single source.** The same `style.css` carries
   `@page` and print rules. Where the PDF engine can't do paged CSS (WKWebView has no margin boxes for running
   headers and page numbers; screenshot in §5), pile fills the gap from the profile's `[pdf]` settings. The engine
   itself is chosen in `pdf.md`. **Second choice:** a Typst template (`print.typ`) in the same profile for PDF only.
   It gives the best paged control, but it is a second template language and +25–27 MB.

## 1. Pages and probes

Pages (the same set as `pdf.md`, copied read-only from the journal): `long.md` (a 16.7 KB day page, 33 headings,
13 fences), `tables.md` (27 table rows, code, 13 PNGs), `math.md` (= `crates/pile-editor/tests/fixtures/math.md`,
228 formulas), `features.md` (every pile syntax once), and a new `torture.md` with D24's edge cases: frontmatter,
`$5 and $10`, an e-mail, every subset tag, `<script>`/`onclick`/`<iframe>`, an HTML block, wikilinks, an embed with
a width, an `<img>` block, unequal dash runs, a GitHub alert, tasks, entities, ```` ```math ````, and a
"Private:" section.

| Probe | What it is |
|---|---|
| `rs/own` | pile-markdown (path dependency, read-only) → `Syntax` → export tree → HTML; profiles, minijinja, declarative transforms |
| `rs/pd` | D27 as written: pile's **vendored** pulldown-cmark rev with pile's exact `ingest::options()`, its `html::push_html`, the reference export's swaps (syntect classes, RaTeX SVG, images as `data:`), and the three transforms as event-stream filters |
| `rs/cm` | comrak 0.56: AST, the same transforms by tree surgery, a syntect highlighter adapter and a `create_formatter!` for math |
| `rs/mdrs` | markdown-rs 1.0 `to_html` + `to_mdast` |
| `typst-pandoc/` | Typst 0.15.1 HTML export through a user `.typ` template; Pandoc 3.12.1 with a template, CSS and a Lua filter |
| `tpl/` | size probes: minijinja, tera, handlebars, upon, toml |
| `scripting/` | the same three transforms in declarative TOML, Rhai, Lua (mlua), wasmi, minijinja; escape attempts |
| `swift/wksnap` | what the agent would see: an offscreen `WKWebView` snapshot to PNG; PDF pages to PNG with PDFKit |

Every size probe also runs the baseline's work (syntect, RaTeX, images), so fat LTO keeps the same base code. Sizes
are the stripped Mac binary with pile's release profile, minus `base` (4,693,472 B).

## 2. The generators

### 2.1 Fidelity: does the export show what pile shows?

![The torture page through own, pd, comrak and markdown-rs](export/generators-torture.png)

`torture.md` through the four Rust generators (WKWebView snapshots). Left to right: **own**, **pd** (D27 as
written), **comrak**, **markdown-rs**.

| torture.md | pile's editor | own | pd (pulldown writer) | comrak | markdown-rs | Typst HTML | Pandoc |
|---|---|---|---|---|---|---|---|
| frontmatter | hidden (D26) | hidden; keys go to templates as `meta` | **`<hr>` + an `<h2>` of the YAML** | hidden | hidden | **`<hr>` + `<h2>`** | parsed into template variables |
| `costs $5 and $10` | text | text | text | text | **math** | text | text |
| `sahil@example.com` | link | `mailto:` | **text** | `mailto:` | `mailto:` | not checked | not checked |
| `==hl==` | yellow | `<mark class="hl-yellow">` | `<mark>` | `<mark>` | **literal `==`** | `<mark>` through the template | `<mark>` (`+mark`) |
| `<mark style="background:#ADCCFFA6">` | blue | colour kept, class `hl-blue` | passed through | passed through | passed through | only through `html.elem` | passed through |
| `<script>`, `onclick`, `<iframe>` inline | shown as source | shown as source | **passed raw: runs in a browser** | **passed raw** (all-or-nothing `unsafe`; 0.56 has no tag filter) | script and iframe escaped, `onclick` **raw** | text | **passed raw, and ran** |
| `<div>` HTML block | source | `<pre>` source | **raw** | **raw** | **raw** | dropped | raw |
| `[[Other note\|alias]]` | link | link, class `wikilink`, target rewritable | link | link | **literal** | link | link |
| `![[x.png\|200]]` | image, 200 px | embedded, `width=200` | embedded, **width lost** | **literal text** | **literal** | n/a | n/a |
| `<img src=… width=120>` block | image | embedded `data:` | **relative path, not embedded** | same | same | n/a | embedded with `--embed-resources` |
| dash runs 24:4 | widths 86/14 % (D17) | `<colgroup>` 85.7/14.3 % | **none** | **none** | **none** | **none** | only if a row is over 72 chars |
| `> [!NOTE]` | plain quote | alert (a probe extra) | plain quote | alert | plain quote | plain quote | plain quote |
| ```` ```math ```` | display math | display math | display math | **code block** (fixable) | code block | not checked | not checked |
| lists in `long.md` (`<li>`) | 149 | 149 | 149 | 149 | 149 | 149 | **58** by default (Pandoc needs a blank line before a list; `+lists_without_preceding_blankline` gives 149) |

The bold cells are where an option differs from pile. Every one of the `pd` cells can be patched with an event
filter. But each patch repeats a decision `ingest.rs` already made: the subset pairing, `<img>`-only HTML blocks,
the e-mail scan, frontmatter at byte 0, delimiter widths. That makes it a second reading of the same bytes, which is
what D27 rules out ("the editor's renderers are the only ones").

Gaps in the own probe that a product must close: reference links (resolve them through the `RefDef` spans);
entities (see question 4 in §6); indentation of fenced code inside list items; and a real YAML reader for `meta` (the
probe reads `key: value` lines).

### 2.2 Speed

Median of 15 warm runs inside one process, release build, load average 100–220. Read the columns against each
other, not as absolute numbers.

| ms | long | tables | math |
|---|---|---|---|
| own, pile's look | 8.7 (parse+tree 0.35, transforms 0.006, blocks 8.3, page 0.02) | 4.1 | 117 (blocks 116: RaTeX) |
| own, `blog` profile (page and 3 block templates) | 9.1 | 12.4 (page 6.5: 4 MB of images passed through the template) | 218 ¹ |
| own, `client-report` profile | | 10.0 | |
| pd (pulldown writer) | 7.3–8.9 | 6.2–7.6 | 91–96 |
| comrak | 12.6–80 | 3.2–5.2 | 124–590 |
| markdown-rs (no code colours, math or images) | 4.6 | 4.6 | 3.3 |
| Typst HTML, convert + warm compile (load 660–770) | 100 + 4 | 5 + 103 | 55 + 128 |
| Pandoc, whole process (load 660–770) | 1,751 (166 without highlighting) | 317 | 348 |

¹ The probe renders each templated paragraph's inline HTML twice (once as `html`, once as `inner`), so the formulas
are drawn twice. A product renders them once. Passing `content` into the page template copies it; splicing the body
in after the shell renders avoids that [INFERENCE].

### 2.3 Size

| Added to pile (stripped, Mac) | Δ |
|---|---|
| pd: vendored pulldown `html.rs` + glue | +0.08 MB |
| comrak 0.56 (no default features) | +0.25 MB |
| markdown-rs 1.0 | +0.50 MB |
| own without templates (pile-markdown, which pile already ships, + toml + renderer) | +0.43 MB |
| own: minijinja 2.24 on top | +1.01 MB |
| Typst 0.15.1 HTML (typst + typst-html; iOS +25.1 MB; +284 crates) | **+25.2 MB** |
| Pandoc 3.12.1 | 257 MB external binary, GPL-2.0+, links Homebrew's `libgmp`, no iOS [INFERENCE] |

| Template engine (page shell only) | Δ | Notes |
|---|---|---|
| minijinja 2.24 (builtins, serde, loader, macros, fuel) | +0.99 MB | 3.0.3: +1.10 MB (scripting probe) |
| tera 2.4 (no default features) | +0.81 MB | |
| handlebars 6.4 (no default features) | +0.40 MB | |
| upon 0.11 | +0.17 MB | |
| toml 0.9 (parse + serde), for `profile.toml` | +0.17 MB | serde_json is already in pile, so `profile.json` would cost 0 |

| Transform layer (scripting probe; includes its tree +0.23 MB) | Mac Δ | iOS Δ |
|---|---|---|
| declarative TOML | +0.19 MB | +0.19 MB |
| Lua 5.4.9 (mlua 0.12.2, vendored) | +0.90 MB | +0.86 MB |
| wasmi 2.0 | +1.26 MB | +1.25 MB |
| Rhai 1.27 | +2.45 MB | +2.40 MB |

pile is 19.0 MB against a 20 MB budget (`PLAN-editor.md`, E6). The recommendation (minijinja + toml, no scripting)
adds about 1.2 MB: 20.2 MB, just over the budget. Using `profile.json` instead of TOML saves 0.17 MB. upon instead of
minijinja saves another 0.8 MB, at a cost to the template language (§2.4).

### 2.4 Each option, judged

**pulldown-cmark's HTML writer, with event-stream transforms (D27 as written).**
- *Control:* a flat event stream. Rewriting a link is a one-line `map`. Anything structural is clumsy:
  - dropping a section means collecting the heading's text across events first;
  - numbering means inserting events;
  - there is no data model for templates to receive.
- *Fidelity:* the writer passes every HTML event through, so the subset rule, `<img>` blocks, frontmatter, widths and
  e-mails all need patches that restate what `ingest.rs` decides (§2.1).
- *Size and speed:* +0.08 MB, and as fast as own. The writer is already vendored, but compiled only for tests.
- *Maintenance:* free with the parser.
- *Verdict:* cheapest, but it is a second interpretation, and it gives the least control.

**A renderer from pile's own parse (recommended).**
- *Fidelity* follows by construction: the spans are what the editor draws, including the parts no other parser has
  (Typora's `$` rule, subset pairing, Highlightr colours, embed widths).
- *Control:* the export tree is the data model that templates, transforms and the agent all see (§3.2).
- *Cost:* the probe is about 1,100 lines (`doc.rs` 448, `render.rs` 284, `transform.rs` 149, `main.rs` 223). Its
  parse plus tree costs 0.3–0.4 ms on these pages.
- *Maintenance:* every new `SpanKind` also needs an export case. A test can check that each kind has one, as the
  range goldens already do.

**comrak.** The most capable Markdown library for this:
- a mutable AST (`detach`, `prepend`, `Raw` nodes);
- a highlighter adapter and per-node formatter overrides (`create_formatter!`);
- GitHub alerts and frontmatter built in;
- +0.25 MB.

But it is a third reading of the bytes (I11). It can't do the subset rule: raw HTML is all or nothing, and 0.56 has no
tag filter. It has no `![[embed]]` and no widths, and `parsing.md` measured it about 3× slower than pulldown. It is
what you'd pick if pile didn't already have its own parse.

**markdown-rs.** It has an mdast, but no mdast-to-HTML, so a transformed tree needs your own renderer anyway. It has
no highlight or wikilinks, and its `$` rule differs: `$5 and $10` became math. No release since 1.0.0 (2025-04-23).
Rejected.

**Templating engines, judged for user-editable templates.**
- **askama** compiles templates into the binary, so it gives no control at run time. Rejected.
- **minijinja** is Jinja2's syntax by Jinja2's author, which the agent writes fluently [INFERENCE]. It has autoescape,
  fuel and recursion limits, a loader that keeps paths inside the templates folder (it refuses `..` and dot
  segments; `/etc/passwd` was "not found"), a strict-undefined mode, and errors with file:line. Size +1.0–1.1 MB.
- **tera 2** is Jinja-like, +0.81 MB, with fewer sandbox knobs [INFERENCE].
- **handlebars** is logic-less (helpers are Rust), +0.40 MB. Templates can't compute, so pile has to precompute
  everything.
- **upon** has no expressions beyond paths, filters and truthiness, and no autoescape by default. +0.17 MB. The
  `client-report` page template's `selectattr`/`length > 2` wouldn't be expressible.
- **liquid** (last release 2025-02) was not measured.
- *Verdict:* minijinja for control and agent fluency; upon if the 0.8 MB matters more than the language.

**Pandoc.**
- *Control:* the most transform control of anything tested. Its Lua filter (50 lines) did all three transforms,
  its templates see the frontmatter, and its one AST writes HTML, Typst, DOCX, EPUB and LaTeX.
- *Why it can't be built in:*
  - it is a 257 MB GPL binary, with no iOS build [INFERENCE];
  - its Lua filters read `/etc/hosts`, wrote a file and ran commands, even with `--sandbox`;
  - `--sandbox` also stops it embedding pile's own images;
  - its dialect differs from pile's (58 list items against 149);
  - the long page took 1.75 s with highlighting on.
- *Verdict:* only as an optional "if installed" target for formats pile doesn't make. Feeding it pile's export tree as
  Pandoc JSON (`-f json`) would skip its Markdown reader and so its dialect [INFERENCE].

![Pandoc runs the long page's lists into paragraphs](export/pandoc-long-lists.png)

**Typst HTML export.**
- *What works:* one user `.typ` file drove both HTML and PDF (`context target()`). Code classes, embedded images and
  coloured highlights (through `html.elem`) all came through.
- *What breaks:*
  - it warns "under active development and incomplete" on every compile;
  - page setup, `align`, `grid` and others are ignored in HTML, and fills and text styling are dropped silently. So
    the HTML look still has to be CSS;
  - table alignment is lost, task items keep their bullets, and display math isn't centred;
  - math as MathML doesn't stretch matrix brackets in Chrome;
  - Markdown to Typst is another conversion, made from pulldown events.
- *Size:* +25.2 MB.
- *Verdict:* rejected for HTML. As a PDF backend, see §5.

![Typst HTML export of features.md](export/typst-html-features.png)

**mdBook and Zola theming.** These are site generators, not libraries for pile. The idea worth taking is mdBook's:
any file you put in `theme/` replaces the built-in one, and anything missing falls back. Profiles here work that way.
Zola's per-page-type templates plus one stylesheet is the same split as `page.html` + `blocks/` + `style.css`.

**Also considered.** A streaming HTML rewriter (lol_html) or html5ever as a final pass that enforces safety (§3.5),
not as a generator (size not measured). Quarto is Pandoc underneath, with the same limits. JS site generators need a
JS runtime, rejected for MDX's reasons (D24).

## 3. The control surface

### 3.1 Layers, cheapest first

| Layer | File | Changes | Who writes it |
|---|---|---|---|
| Look | `style.css` | fonts, colours, spacing, code colours (`.c-keyword`…), highlight colours (`.hl-blue`), print rules, `@page` size and margins | user, agent |
| Settings and transforms | `profile.toml` | template variables (`[vars]`), images embedded or linked, the declarative transforms (§3.3), PDF header and footer (§5) | user, agent |
| Page shell | `templates/page.html` | `<head>` (title, meta, keywords from the page's own frontmatter), site header and footer, cover, contents list, where the body goes | agent mostly |
| Block overrides | `templates/blocks/<kind>.html`, kinds: `heading`, `paragraph`, `quote`, `list`, `code`, `math`, `table`, `html`, `rule` | wrap or replace one kind of block. Each template gets `block` (its data), `html` (pile's own rendering) and `inner` (the rendered inline content), so it can **wrap** pile's output instead of rewriting it. Code colouring and math stay pile's | agent mostly |
| Escape hatch (not now) | `transform.lua` | anything the settings can't do, run sandboxed (§3.5) | agent |

Both example profiles are in `/tmp/e7-export/Pile/export/`:
- **`blog`** (70 lines): a serif column, site header and footer, heading anchors, code in `<figure>` with a language
  caption, image-only paragraphs as `<figure>`, wikilinks to `/notes/{name}/`, the Private section dropped.
- **`client-report`** (82 lines): a cover, a two-column contents list, A4 with a running header, "Confidential" and
  "Page n of N" in `@page` margin boxes, coloured table heads, alerts as callouts, highlights and Private sections
  dropped.

![blog profile on the long day page](export/profile-blog.png)

### 3.2 The export tree (what templates and transforms see)

Blocks:
- `heading {level, id, number, content}`
- `paragraph {content}`
- `quote {alert, blocks}`
- `list {ordered, start, tight, items: [{task, blocks}]}`
- `code {lang, text}`
- `math {tex}`
- `table {align, widths, head, rows}`
- `html {source}`
- `rule`

Inlines:
- `text`, `strong`, `emphasis`, `strike`
- `highlight {colour, css}`
- `code`
- `link {url, wiki}`
- `image {src, alt, width}`
- `sub`, `sup`, `underline`, `break`
- `math {tex, display}`
- `source` (HTML pile doesn't render)

The page context: `title` (the frontmatter title, else the first heading, taken before transforms), `meta` (every
frontmatter key the page already has: `created`, `tags`, Obsidian's properties), `toc` (`level, id, number, text`),
`vars`, `profile`, `page`, `words`, `css`, `content`.

### 3.3 Transforms, as data

Measured in the probe: `drop_sections` (heading text contains…), `drop_title`, `number_headings` (levels),
`rewrite_links` (suffix from → to), `wikilinks` (`link` with a URL pattern, or `text`), `html_blocks` (`source` or
`drop`), `remote_images` (`keep` or `drop`), `drop_highlights`.
- *Cost:* 2–32 µs on these pages; 12 µs for the scripting probe's three.
- *Errors:* with `deny_unknown_fields`, the agent gets line, column and the valid keys, e.g. `unknown field
  'number_heading', expected one of …`.
- *The limit:* each new kind of transform is a Rust change. That is the trade for nothing running.

The scripting probe ran the same three transforms in Lua, Rhai, wasmi and minijinja, with byte-identical results.
Where scripting would go:
- **Lua** is the best escape hatch: +0.9 MB, 0.2 ms to run (about 1.9 ms with conversion in and out), and Pandoc-style
  filters that LLMs know.
- **Rhai** is safe only once configured. A plain `Engine::new()` read a `.rhai` file from an absolute path and ran
  `eval`. It is also +2.45 MB and 25–40× slower.
- **wasmi** needs a compiler to author anything, so the agent on an iPhone can't write a filter.
- **minijinja as a transform layer** gave silently wrong output on a typo.

### 3.4 Where profiles live

`~/Pile/export/<name>/`:
- **In the pile, so they go where the pile goes.** That depends on sync carrying non-Markdown files ("Not yet: images
  and other files in the pile", `PLAN-sync.md`).
- **Readable by the agent's existing tools** (scope `~/Pile/**`).
- **Not in `.pile/`.** The agent's deny list covers it, and D24 keeps `.pile/` for what happened to a document, not
  what it looks like.
- **Not in `agent/`.** The profiles are yours, not the agent's. The agent's folder holds the skill that teaches it
  profiles.

pile ships two built-in profiles with no files:
- **pile:** the editor's look (light and dark through `prefers-color-scheme`).
- **plain:** mail-safe, for Copy as Rich Text.

A "Customise…" command writes a built-in profile's files into a new folder to start from.

**D24 still holds.** A profile describes a destination (my blog, a client report), like a printer setting or a site
theme. It is shared by many pages, and nothing in it is about one document. pile never writes an "export with"
key into a page. Templates only read the frontmatter keys a page already has. The last profile used for a page can
be remembered in `.pile/` as history ("exported with client-report on …"), which D24 allows.

### 3.5 Safety

**Templates (minijinja).** Each attempt and what happened:

| Attempt | Result |
|---|---|
| `{% include "../../blog/profile.toml" %}` | template not found |
| `{% include "/etc/passwd" %}` | template not found |
| 10⁵×10⁵ loop | "engine ran out of fuel" |
| a recursive macro | "recursion limit exceeded" |
| `block.__class__` | undefined |

All errors gave file:line. Gaps, and the guard pile needs for each:
- **Memory.** Fuel counts instructions, not bytes: `"x" * 100000000` wrote a 100 MB page, and the scripting probe
  grew one to 2.9 GB. Guard: cap the output size, and render off the main thread [INFERENCE].
- **Symlinks.** minijinja's path check doesn't follow symlinks out of the folder. Guard: pile's `Policy`
  canonicalises paths.
- **Typos.** The lenient default makes them silent. Guard: `UndefinedBehavior::Strict`.

**Output.** A template can still write `<script>`, `on…` attributes or a remote font link into the HTML (Typst's can
too). D24 says pile never runs scripts or loads remote content, so the export ends with a pass that pile owns:
- remove `<script>`, event attributes and `javascript:` URLs;
- refuse remote URLs everywhere except `<a href>`;
- put a CSP `<meta>` first in `<head>`: `default-src 'none'; img-src data:; style-src 'unsafe-inline'; font-src data:`.

A browser applies every CSP it finds, so a template can add another one but can't loosen pile's. Remote fonts or a
script become an explicit profile setting if Sahil ever wants them [INFERENCE: lol_html or html5ever for the pass,
size not measured].

**Transforms.** Declarative transforms run nothing. If Lua is added:
- its environment is stripped to `string`, `table`, `math` and `utf8`;
- memory is capped at 64 MiB, with an instruction hook;
- chunks are text-only;
- each export gets a fresh state.

Every escape attempt in the scripting probe failed: `io`, `os`, `require`, `load`, `dofile`, bytecode, `_G`. A
downloaded pile's profiles are treated like project skills: their templates are harmless, but a filter doesn't run
until you trust the folder (`PLAN-v0-agent-platform.md` §3).

## 4. How the agent helps

**Tools.** pile's agent is read-only today (`PLAN-v0-ask.md` §2), with one append-only exception, `note_feedback`.
Profiles need the same kind of narrow exception:

| Tool | Does | Scope |
|---|---|---|
| `export_preview(page, profile, format = "html" \| "pdf", width?, pages?)` | renders and returns PNGs: the first screens of the HTML, or PDF pages; plus warnings (template errors with file:line, missing images, dropped HTML) and the outline | read-only; writes only to a temp folder and the Review in Browser file |
| `export_write(profile, path, content)` | writes one text file (`.toml`, `.css`, `.html`) atomically, with a size cap | `~/Pile/export/<profile>/**` only; the first use in a thread asks once |
| `read_file`, `list`, `search` | already reach `~/Pile/export` | unchanged |
| skill `pile-export` | the tree (§3.2), the classes, the context variables, every setting, and both example profiles | shipped by pile in `~/Pile/agent/skills/`; loaded only when needed |

The previous version of each written file is kept, so Undo can bring it back (open question 6).

**Seeing the result.** `swift/wksnap` loads the export into an offscreen `WKWebView` and snapshots it. The same API
exists on iOS.
- *Cold process* (start + load + snapshot): 0.53–1.97 s.
- *The snapshot alone:* 44–474 ms (under load).
- *In pile* the view stays warm, so a preview is about render + snapshot ≈ 0.1–0.2 s [INFERENCE].
- *PDF pages* to PNG with PDFKit: 0.12 s for two pages.

A model without image input (some local models) gets the warnings, the outline and the HTML text instead.

**The loop, run by hand** ("a one-pager for a client", `tables.md`):

| v1 (`profile-client-v1.png`) | v2 (`profile-client-v2.png`) |
|---|---|
| ![](export/profile-client-v1.png) | ![](export/profile-client-v2.png) |

1. Write `client-report` (§3.1) and preview it.
2. The screenshot shows "1. 1. Shape" throughout: the page already numbers its own headings. It also shows an
   `id: 01M59…` heading in the contents list. That is an appended note's frontmatter, which CommonMark (and pile)
   read as a setext heading.
3. Two edits: `number_headings = []`, and the contents list built from the h2s. Render and snapshot again: 10 ms +
   50 ms.
4. A third round could drop the stray heading with `drop_sections = ["id:"]`.

v1 also showed a renderer bug in the probe: the title was taken after `drop_title` had removed the first heading.
That was fixed in the renderer, not the profile.

**Review in Browser** (D27) runs alongside. Each `export_write` re-renders the review file, so Sahil watches the page
change in his browser while the agent works.

For "make this look like my blog", the agent needs the blog's look as input. pile fetches nothing remote (D24), so
that is pasted CSS, a screenshot, or an MCP server that can fetch, with the user's approval.

## 5. One pipeline for HTML and PDF

![The same client-report profile printed by Chrome headless (left) and WKWebView (right)](export/pdf-chrome-vs-webkit.png)

Page 2 of the same HTML and CSS. **Chrome** (left) draws the `@page` margin boxes: "Acme Corp · Proposal" at the
top, "Confidential" and "Page 2 of 21" at the bottom. **WKWebView** (right) ignores all three, and it dropped the
table head's colour, because the profile didn't set `print-color-adjust: exact`. `pdf.md` measured the rest:
- **WKWebView** splits table rows, doesn't repeat the table head, and makes no outline or tags.
- **Chrome and WeasyPrint** do full paged media, but only if installed, and never on iOS.

| | A. HTML+CSS is the source for both | B. One Typst template, two backends | C. HTML from the profile, plus a Typst `print.typ` for PDF |
|---|---|---|---|
| What you edit | `style.css` (with `@page`, `@media print`) + templates + `profile.toml` | one `.typ` | everything in A, plus `print.typ` |
| The PDF matches the HTML (D27) | yes: the same HTML, paged | yes for content; the HTML look still needs CSS, since Typst drops fills and text styling in HTML | no: two looks kept in step by hand or by the agent |
| Paged control | as good as the engine. Chrome/Weasy: everything. WKWebView: size, margins and breaks, but no margin boxes | Typst's: running headers via `query`, counters, outline, tagged PDF/UA, rows kept whole, head repeated (`pdf.md`) | Typst's |
| Template languages | CSS + Jinja | Typst (+ CSS for HTML) | CSS + Jinja + Typst |
| Size | 0 for WKWebView | +25–27 MB | +27 MB |
| HTML quality | pile's renderer | experimental | pile's renderer |

**Recommendation: A.**
- One profile and one stylesheet decide both formats.
- The browser review shows what the PDF holds.
- The agent learns one set of files.

Where the engine lacks paged CSS, pile fills in from `profile.toml`:
- `[pdf] header` and `footer`: minijinja strings with `title`, `page` and `pages`, drawn on each page by pile after
  printing;
- an outline from the tree's headings;
- `paper` and `margins` as defaults, when `style.css` has no `@page`.

The same profile then prints its headers natively wherever an engine supports margin boxes.

**Second choice: C.** Take it if `pdf.md` concludes that WKWebView's paged gaps (split rows, no tags) can't be filled
and the +27 MB is acceptable: keep A for HTML and add `print.typ` to the profile. B is out: its HTML half is
experimental and still needs CSS.

## 6. Open questions for Sahil

1. **Template engine size.** minijinja (+1.0–1.1 MB, Jinja2's language) puts pile at about 20.2 MB, over the 20 MB
   budget. upon (+0.17 MB) has no comparisons or computed expressions. Take minijinja and revisit the budget?
2. **`profile.toml` or `profile.json`.** TOML is easier to write by hand (+0.17 MB). JSON costs nothing, since pile
   already ships serde_json.
3. **Scripting.** Leave transforms declarative for now, and add sandboxed Lua (+0.9 MB) only when a real export needs
   something the settings can't express?
4. **Entities.** pile has no span for `&amp;`, so the editor shows it as written [INFERENCE from the parse]. An export
   can follow pile, showing the source, or CommonMark, showing `&`. The probe follows CommonMark.
5. **Scripts in exports.** Should a profile ever be able to opt into scripts or remote fonts, or does D24's "never"
   hold for exports too (the CSP in §3.5)?
6. **Undo for profile files.** pile's edit log covers Markdown pages. Should profile files get the same history, or a
   simple "previous version" copy?
7. **Sync.** Profiles only travel between devices once sync carries non-Markdown files. Is that soon enough, or
   should profiles wait for it?

## 7. Files

- Probes and outputs: `/tmp/e7-export/rs/{own,pd,cm,mdrs,pulldown-pile}`, `tpl/`, `scripting/`, `typst-pandoc/`,
  `swift/wksnap.swift`.
- Binaries: `bin/`.
- Profiles: `Pile/export/{blog,client-report}`; the template escape tests in `Pile/export/evil`.
- Outputs: `out/<generator>/`.
- Screenshots: `png/`.
- Sub-notes: `notes/typst-pandoc.md`, `notes/scripting.md`.
- Screenshots kept with this note: `export/*.png`.
