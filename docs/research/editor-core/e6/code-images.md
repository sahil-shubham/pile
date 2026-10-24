# E6 code cards, images, diagrams and math (D17, D24, D28)

Read-only research, 2026-10-24. `ED` = `crates/pile-editor/src`, `PM` = `crates/pile-markdown/src`, `P` =
`crates/pile/src` (pad.rs line numbers as of 2026-10-24 mid-switch; E5Switch is editing it), `GL` =
`~/ref/gpu-lexer`. Probes are throwaway, under `/tmp/e6-hl` (highlighters), `/tmp/e6-img` (image decode),
`/tmp/e6-math` (pulldown math), each with its own `CARGO_TARGET_DIR`. Anything not observed is [INFERENCE].

## 0. Findings that change or sharpen the plan

1. **Measured on 1,003 of Sahil's fences: syntect (default grammars) is the most accurate, the calmest and small.**
   Against Shiki 4.4.3 mapped by gpu-lexer's own `classFromScopes`, on every language but shell: syntect agrees
   on 94.8% of parts and false-colours 2.5% of plain ones; tree-sitter 68.1% / 32.7%; gpu-lexer 77.4% / 35.9%.
   Size: syntect +1.9 MB stripped, the 8 tree-sitter grammars +8.6 MB (pile is 12.5 MB today). Warm p99 per block:
   syntect 2.7 ms, tree-sitter 0.32 ms, gpu-lexer 19.7 ms (its unoptimised JS CPU reference). §1.4.
2. **Unlabelled fences should stay plain.** In this corpus they are mostly command output, file trees, tables and
   prose. gpu-lexer colours 41% of the parts in those and 57% in ```` ```text ```` fences, which the writer marked as
   plain. The PLAN's "only gpu-lexer can colour them" is true, but colouring them is mostly false colour. §1.4.
3. **The PLAN's counts were remeasured.** Same four roots, 2026-10-24: 4,485 fences, **24.6% unlabelled**. Of the
   labelled ones: bash 38.7%, go 20.6%, python 13.3%, sh 8.9%, sql 5.6% (bash+sh 47.5%). PLAN D17 says ~7,800 /
   20% / 34%. [INFERENCE] the 2026-10-10 count counted fence *lines* with a regex (§1.3), not blocks.
4. **Porting gpu-lexer doesn't mean porting the shader.** Its training package has a complete CPU forward pass in
   ~250 lines of JS: `treeProbabilities` with `hybridLeaves`, `descend` and `classify`
   (`GL/packages/training/src/tree-model.js:306-533`), plus `createTreeRecord` (`:254-304`). It runs the deployed
   int6 checkpoint (`training/active`, run `20260916T055435.785Z`, the same run as `MODEL_CARD.md`). I ran it
   unchanged. The port is therefore ~400 lines of Rust, not the "~1,100-line shader" D17 names.
5. **A highlighter has a ready slot in layout, but not via host marks.** `HostMark.text` colours already reach the
   runs (`ED/layout.rs:950-956`, `ED/style.rs` `with_text_colours`), keyed per unit (`ED/layout.rs:864-869`).
   Every host-mark change clears all layouts, though (`ED/editor.rs:722-727`). Code classes should get their own
   per-unit key field, fed from a per-block cache, so only the edited block's units reshape.
6. **Images can't be inline atoms in Sahil's notes: they are screenshots.** In `~/Pile`, 26 of 63 image references
   share a line with text, e.g. `- ![Screenshot …](../assets/x.png) -- The … is …` or `… ![[Pasted image ….png]]` at
   the end of a task. Capping them to the line height (the only I4-safe inline atom, since GPUI's `WrappedLine`
   has one line height) would make them useless. **Proposal:** draw every image as a **row widget under the line
   that holds it**. Its height comes from the parse and the image's size, never from the caret (I4), and the line
   stays editable source under D10. `LineFragment::Element` stays for inline math only. §2.4.
7. **`#fragment` image paths are Missing today.** `images::resolve` joins the target as written (after
   percent-decoding) and then looks it up by file name (`P/images.rs:143-169`). `![](image.png#center)` looks for
   a file called `image.png#center` and fails. Only `![[…]]` splits at `#` (`P/images.rs:72`). Row 108 needs: try
   as written, then without `#…`. §2.6.
8. **pulldown's math accepts `$x$5`; Typora's rule doesn't.** Probe (pulldown-cmark 0.13, `ENABLE_MATH`):
   `"$x$5"` → `InlineMath("x")`. Both rules reject `$5 and $10`, `$ x$` and `$x $`. `$$\na \\ b\n$$` →
   `DisplayMath`, and a blank line inside breaks it, as `parsing.md` §5.1 says. pile also doesn't enable
   `ENABLE_MATH` yet, and drops math events (`PM/syntax/ingest.rs:16-23`, `:481-482`). §3.2.
9. **Row 40's gate conflicts with D10 for images.** D10 reveals a span whose closed range holds the head
   (`PLAN-editor.md:371-375`). An image source at the caret's edge therefore opens, and → walks into it: there is
   no "one stop over" to take. With images as row widgets (finding 6) the conflict goes away for images, because
   nothing sits in the line to step over. It stays for inline math. §3.2.

## 1. Code cards and the `Highlighter`

### 1.1 What exists

- `BlockWidget::CodeCard { fenced, language }` (`PM/decoration.rs:293-294`). The language is the first
  whitespace-separated word of the opening fence's info string, case and spelling kept
  (`PM/decoration.rs:385-391`, test `PM/decoration/tests.rs:78`). That covers row 88 ("reaches the highlighter
  unchanged") as long as the provider receives this string. Pandoc's `{.python}` arrives as `{.python}`, and
  aliases are the provider's job.
- The card: `place` pads above the first code unit and below the last, and records `BlockLayout.card`
  (`ED/layout.rs:885-913`). `paint_backgrounds` draws it (`ED/element.rs:236`). Code runs use the code font, and
  code lines get no span background (`ED/style.rs:208-213`).
- The Tab indent unit is built: `code_unit`, "a tab if its lines indent with tabs, else the smallest run of spaces,
  else four spaces" (`PM/commands/structure.rs:1090-1092`), with tests (`structure/tests.rs:183-186`). Shift-Tab:
  row 80 is COVERED.
- `EditorStyle` has `code_text` and `code_background` only (`ED/style.rs:70-72`). It has no `code_classes` yet,
  though `e3/interaction.md:861` already sketches `code_classes: [Hsla; 9]`.
- No provider is built (`PLAN-editor.md:1002-1003`).

### 1.2 The provider (D17, D18)

```rust
// pile-editor
#[repr(u8)] pub enum CodeClass { Plain, Comment, String, Number, Keyword, Type, Function, Constant, Operator }
pub trait Highlighter: Send + Sync + 'static {
    /// `lang` is the fence's info word as written (row 88); None for indented code and bare fences.
    /// Ranges are byte ranges into `text`, sorted and disjoint; uncovered bytes are Plain.
    fn highlight(&self, lang: Option<&str>, text: &str) -> Vec<(Range<usize>, CodeClass)>;
}
```

- **Text passed:** the code lines between the fences, with each line's container prefix removed (`> `, list
  indent). Code in a list or quote otherwise reaches the grammar with `>` in it. The editor maps the result back
  through the per-line prefix offsets it already has (`LineInfo.prefix`).
- **Run off the UI thread:** `cx.background_spawn`, as pile's image decode is (`P/pad.rs:1777-1802`).
  - Cache key: `(content hash, lang)`. Block id is used only to drop entries for blocks that are gone.
  - A block highlighted for the first time shows plain until the result lands (D17).
  - After an edit, keep the old spans **mapped through the `ChangeSet`** until the new result lands. Otherwise
    every keystroke in code flashes plain for a frame or two. [INFERENCE: D17 says "until it returns, the block
    shows unhighlighted", which reads as first load.]
- **Into layout:** each code unit takes its slice of the block's spans into `UnitKey` as unit-relative
  `(from, to, class)`, the same way `host` does (`ED/layout.rs:93-104`, `:864-869`). Runs are coloured with
  `style.code_classes[class]`. A result for one block reshapes only that block's changed units.
- **Language label:** the top right of the card, painted while the caret is inside (D17). It reads
  `CodeCard.language`. While the caret is inside, the fences show too (D10, `PLAN-editor.md:381-383`).
- **Line numbers (row 82):** the PLAN has no setting for them yet. **Needs a decision:** a `ViewConfig` flag.
  - Code units are one per source line (`ED/layout.rs:325-341`), so a number is painted at its unit's `slot.top`
    in a gutter inside the card's left padding.
  - A resize relayouts the units (`width_bits` in `UnitKey`, `ED/layout.rs:870`) and `place` restacks them, so
    the numbers follow their lines without extra work.
  - With numbers on, the code inset grows by `digits(max line) × char width`, which `ED/style.rs:176-178`
    computes.

### 1.3 The corpus and how to measure it

- **Where the notes are.** `notes-corpus.md` covers only Second-Brain and the Typora-era repos. Neither is in
  pile's folder. The 2026-10-10 "~7,800 fences" count used this command (session
  `2026-10-08T04-21-44-333Z_01a119be…` transcript):
  `find a private agent-skills repo ~/Pile pile-reimagined/docs bhatti/docs -name '*.md' | xargs grep -h -E '^\s*(```|~~~)[A-Za-z0-9_+.-]*\s*$'`.
  - This note's extraction and scoring: `/tmp/e6-hl/extract_and_score.py extract|score` (reproduces the
    tables below).
  - `~/Pile` is now a symlink to `~/Projects/journal`, created 2026-10-12 22:25, after that count. A plain `find`
    doesn't follow a symlink argument and today sees **0** files under it. Whether the 10-10 count saw the notes
    is unknown [INFERENCE]. Use `find -L` or the real path.
  - Today: journal 652 `.md`, agent-skills 819, pile docs 76, bhatti docs 133.
- **Fence extraction:** a CommonMark-ish state machine (opener ≤3 spaces of indent; closer the same character,
  at least as long). This gives 4,485 blocks: skills 2,598, bhatti 1,759, pile docs 96, journal 32.
  - Sizes: p50 260 B / 6 lines, p90 944 B, p99 3.1 KB / 82 lines, max 103 KB / 1,290 lines.
  - Labels (top): bash 1,307; none 1,104; go 696; python 451; sh 300; sql 190; json 123; yaml 76; text 47;
    html 33; rust 30; markdown 20; toml 17; diff 13; typescript 10; mermaid 9.
- **Reference labelling:** Shiki 4.4.3 (gpu-lexer's pin, `GL/packages/training/package.json:25`) with
  `includeExplanation`, mapped by `classFromScopes` copied from `GL/packages/training/src/classes.js:43-63`. This
  is the exact taxonomy and teacher gpu-lexer was trained on.
- **Units:** non-whitespace *parts* (word runs `[A-Za-z0-9_\x80-\xff]+` or single symbols, approximating
  gpu-lexer's part split, `GL/architecture.md` "Source preparation"); a part's class is its first byte's.
- **Metrics:**
  1. **binary size:** stripped, `lto = "fat"`, `codegen-units = 1`, release arm64, minus a baseline binary that
     only reads the corpus;
  2. **p50/p99/max per block:** warm, plus first use per language, on the Mac, release;
  3. **agreement:** class equal to the reference, per part;
  4. **false colour ("calm"):** the share of parts the reference calls plain that the candidate colours;
  5. **missed:** the share of styled parts the candidate leaves plain;
  6. **label coverage.**
- **Caveat 1 (measured): Shiki's shell reference is degenerate.** It colours **98% of bash/sh parts**, because
  arguments are `string.unquoted.argument.shell`, so false colour on shell can't be measured against it. E6 needs
  a hand-labelled shell sample (100 blocks, arguments plain) or a "calm" policy decided first.
- **Caveat 2 (measured): unlabelled fences have no reference.** Rough split by shape (my regexes), 1,104 blocks:
  - prose, output and other: 765
  - key-value, YAML-ish and logs: 141
  - trees, diagrams and arrows: 123
  - shell: 57
  - JSON: 11
  - code: 7

  To score them, hand-label 100: the language, and "should be plain".
- **Caveat 3:** syntect uses the same grammar family as Shiki (TextMate/Sublime), which biases agreement toward
  it. The tree-sitter capture→class mapping is mine, a first cut (`/tmp/e6-hl/src/main.rs` `class_of_capture`);
  tree-sitter-sequel's captures are the likely cause of its 73% false colour on SQL [INFERENCE].
- **Sample:** stratified, seed 6, up to 120 non-empty blocks each of bash, sh, python, go, sql, json, none, plus
  all yaml (76), text (47), rust (30) and typescript (10): **1,003 blocks**, 836 with a Shiki language.
- **Rerun:** `/tmp/e6-hl`.
  - `bin-syn_ts time all.jsonl` (latency)
  - `bin-syn_ts classes sample.jsonl cand.jsonl`
  - `bun ref/ref.mjs sample.jsonl shiki.jsonl`
  - `bun ref/glx.mjs sample.jsonl glx.jsonl`

### 1.4 Results (measured 2026-10-24, M-series Mac, release)

**Size** (stripped binary; baseline 0.37 MB):

| Candidate | Binary | Δ | Languages |
|---|---|---|---|
| syntect 5.3, `default-fancy` (pure Rust regex), default newlines set | 2.25 MB | **+1.89 MB** | Sublime defaults: no TypeScript, TOML, JSONC [INFERENCE from coverage gap] |
| syntect + two-face 0.4 extra set | 2.82 MB | +2.45 MB | + TypeScript, TOML, … |
| tree-sitter-highlight 0.26 + bash, python, go, json, yaml, rust, typescript(+js query), sql (sequel) | 8.99 MB | **+8.63 MB** | 8 grammars, ~1.1 MB each |
| gpu-lexer | not built | 31 KB weights + ~400 lines [INFERENCE] | none needed |

**Latency** (all 4,485 blocks, warm second pass; first use = the first block of each language in pass one):

| Candidate | Setup | p50 | p90 | p99 | max | per KB p50 / p99 | Slowest first use |
|---|---|---|---|---|---|---|---|
| syntect | 2.1 ms load | 0.170 ms | 0.93 ms | **2.68 ms** | 8.6 ms | 0.72 / 1.95 ms | markdown 37.6, javascript 32.3, bash 14.9, sql 14.0 ms (lazy regex compile) |
| syntect + two-face | 3.0 ms | 0.219 | 1.28 | 3.88 | 12.1 | 1.24 / 2.69 | typescript 70.3 ms |
| tree-sitter | 62.5 ms (8 query compiles) | 0.024 | 0.11 | **0.32** | 0.75 | 0.10 / 0.20 | python 0.7 ms |
| gpu-lexer, JS CPU reference, sample of 1,003 | weights load | 2.11 | — | 19.65 | 48.7 | — | — |

Coverage: syntect labels 3,258 of 3,381 labelled blocks, two-face 3,303, tree-sitter (8 grammars, my alias table)
3,197.

**Agreement with Shiki** (parts; "false" = reference-plain parts coloured; "missed" = styled parts left plain):

| Language (blocks) | syntect agree / false / missed | tree-sitter | gpu-lexer (no language given) |
|---|---|---|---|
| all 836 | **89.2 / 4.2 / 9.9%** | 68.2 / 32.3 / 26.7% | 73.7 / 35.9 / 15.3% |
| all but shell, 596 | **94.8 / 2.5%** | 68.1 / 32.7% | 77.4 / 35.9% |
| bash 120 | 55.9 / 52.7 / 36.6 | 59.3 / 16.3 / 28.8 | 58.9 / 29.1 / 29.3 |
| sh 120 | 75.5 / 62.2 / 18.8 | 77.7 / 25.5 / 15.6 | 58.0 / 44.7 / 25.8 |
| python 120 | 96.3 / 7.7 / 1.2 | 72.8 / 17.8 / 27.4 | 83.0 / 27.2 / 9.7 |
| go 120 | 93.6 / 0.1 / 7.5 | 66.7 / 0.3 / 37.5 | 89.9 / 7.9 / 8.5 |
| sql 120 | 97.8 / 0.4 / 3.2 | 37.2 / 73.0 / 35.6 | 38.6 / 57.7 / 39.6 |
| json 120 | 99.9 / 0.0 / 0.1 | 74.4 / 0.0 / 26.5 | 89.4 / 94.4 / 1.1 |
| yaml 76 | 100 / 0 / 0 | 81.9 / 87.5 / 16.9 | 65.3 / 95.8 / 15.0 |
| rust 30 | 81.1 / 5.2 / 16.9 | 93.3 / 5.8 / 5.7 | 88.7 / 25.9 / 5.6 |
| typescript 10 | 29.7 / 0 / **100** (no grammar) | 82.1 / 40.4 / 5.7 | 90.2 / 24.4 / 3.2 |

- gpu-lexer's 73.7% here against its card's 83.0% on held-out code (`GL/MODEL_CARD.md`) is consistent with
  the card naming shell and SQL as weak spots.
- **Unlabelled fences, gpu-lexer only** (the share of parts coloured):

  | Fences (blocks) | Parts coloured |
  |---|---|
  | all unlabelled (120) | 47.7% |
  | prose, output and other (82) | 41.2% |
  | trees and diagrams (15) | 52.1% |
  | key-value and logs (11) | 64.5% |
  | ```` ```text ```` (47) | 57.0% |

**Reading** [INFERENCE, for the E6 decision]:

- Default to syntect with the default set, and colour unlabelled and `text` fences plain.
- Add the TypeScript and TOML grammars as compiled `.sublime-syntax` dumps rather than all of two-face; the
  extra set costs +0.56 MB and slows the p99.
- Preload bash, python and go on a background thread at startup to hide the 15–38 ms lazy compile.
- tree-sitter is 8× faster but 4.6× bigger and further from the reference, under my mapping.
- gpu-lexer's case rested on unlabelled fences, and these data argue for plain there.
- Still to measure before deciding: a hand-labelled shell sample and the 100 unlabelled blocks (§1.3). Done
  below: the reading holds.

**Hand-labelled samples** (2026-10-24, M-series Mac, release; files, scripts and rerun steps in
`highlight-eval/`):

- **Shell, 100 blocks** (the first 50 bash and 50 sh of §1.3's sample, 8,179 parts). The policy is "arguments
  plain": the command word is a function, reserved words and `export`/`local` are keywords, quoted text and
  here-documents are strings, `#…` is a comment, `$X`/`${…}` are constants, pipes, `&&`, `;` and redirections are
  operators, and everything else is plain (flags, paths, numbers, `<placeholder>`s). `label_shell.py` drafts it;
  I then read every block and fixed what the draft got wrong (`corrections.json`).

  | Candidate | Agree | False colour | Missed |
  |---|---|---|---|
  | **pile's provider** (syntect + the scope rules below) | **96.9%** | **8.3%** | 0.3% |
  | syntect, gpu-lexer's `classFromScopes` as in §1.4 | 86.6% | 30.0% | 5.2% |
  | tree-sitter | 86.9% | 31.7% | 2.0% |
  | gpu-lexer | 62.9% | 51.1% | 17.9% |
  | Shiki (the §1.4 reference) | 71.1% | 92.0% | 0.2% |

  - syntect's false colour came from three scopes. An option's `-`/`--` is `punctuation.definition.parameter`,
    which falls through to operator (458 parts). An assignment's value is `string.unquoted.shell`, so it reads as a
    string. The command word is `variable.function.shell`, which no rule maps, so it stays plain (272 parts).
  - pile's provider makes the dashes plain (and a line continuation's `\`), counts an unquoted word as plain like
    any argument (a here-document stays a string), and makes the command a function.
  - Most of what's left is `<placeholder>`s read as redirections (about 130 of the 192 plain parts coloured as
    operators). No grammar can tell those apart.
- **The same rules against Shiki on §1.3's other languages:** 96.4% agree, 3.6% false colour (§1.4's table: 94.8%
  and 2.5%).
  - `variable.function` is a function only for shell and Go. For Go that brings agreement from 93.6% to 97.3%.
  - Python's calls stay plain, as Shiki has them: mapping all of `variable.function` raised Python's false colour
    from 7.7% to 27.4%.
  - TypeScript through JavaScript's grammar: 81.5% (29.7% with no grammar).
- **Unlabelled, 100 blocks** (§1.3's sample). I read each block and marked whether it should be coloured
  (`unlabelled.jsonl`):
  - **72 plain:** output, logs, trees, diagrams, tables, prose, templates, listings and CLI help.
  - **15 either way:** console sessions mixing a command with its output, dotenv and ini, pseudo-code.
  - **13 code:** 7 shell, 3 Python, 2 JSON and 1 YAML.

  Plain is right or harmless for 87 of the 100. gpu-lexer colours 34.4% of the parts in the 72 plain blocks.
- **Verdict:** syntect holds, with unlabelled and `text` fences plain. pile now uses it (`P/code_highlight.rs`); no
  gpu-lexer port.
- **Cost of pile's provider, measured:**
  - **Binary:** +0.57 MB, from 15.93 to 16.53 MB as `scripts/bench.sh` builds it (budget 20). Only the
    `default-syntaxes` and `regex-fancy` features are on: no themes, HTML or grammar loading. That is why it
    costs less than the probe's +1.89 MB.
  - **Per block, all 4,485 fences, warm:** p50 0.154 ms, p90 0.94, p99 2.69, max 9.2 ms. This runs on the
    background executor, never in a frame.
  - **Preload:** the grammars plus bash, Go, Python, SQL, JSON and YAML take 70.7 ms, off the UI thread when the
    first page opens.
  - **First use after the preload:** slowest are Markdown 45.5 ms, JavaScript 37.9 and Rust 16.4. The block
    shows plain that long.
  - **UI thread:** typing in a 100 KB, 1,300-line code block with a highlighter on costs p50 0.78 ms and p99
    1.19 ms per keystroke, against 0.39 and 0.70 ms without one (`ED/../benches/frame.rs` `*_code_100kb`,
    budget 4 ms).

### 1.5 Caret in and out, and the unholdable paragraph (row 139)

- ↑/↓ out of the card already use the y-scan with `goal_x` (`ED/layout.rs:532-557`, D14). Nothing new for code.
- **What exists:** a document ending in a line break gets a terminal blank line (`ED/layout.rs:363-366`,
  `conceal::terminal_line` with kind `Blank`, `ED/conceal.rs:220-222`), placed below the card's padding
  (`place`). So `"```\nx\n```\n"` already offers an empty line the caret can stand on that writes nothing.
- **What's missing** [INFERENCE from the parse rules]:
  1. A document ending in `` ``` `` with no line break has no line after the card.
  2. After a final **table**, the terminal line isn't a paragraph. A line `x` typed directly under a table row is
     a table row (GFM: a table ends only at a blank line or another block's start).
  3. An unclosed fence swallows to the end (`md syntax::tests::an_unclosed_fence_swallows…`): out of scope, since
     the user is still writing the code.
- **Proposal:** a virtual paragraph line after the last block when it is a code block or table and the bytes
  don't already end in a blank line usable as a paragraph.
  - It has one body row and a caret stop at `doc.len()` with a virtual flag. Nothing is written while it's empty.
  - The first input inserts the minimum separator and the text in one transaction: `"\n"` after a closing fence
    with no line break; `"\n"` (a blank line) after a table ending in `\n`; `"\n\n"` after a table with no final
    line break.
  - A selection or motion away drops it. The heightmap counts its row so scrolling doesn't jump.

## 2. Images

### 2.1 What pile does today (being carried over by E5)

- **Finding references:** `images::refs` covers `![alt](dest)` through pulldown, then `![[…]]` with `|width` and
  `#part` split off, image extensions only (`P/images.rs:50-84`).
- **The parser:** `SpanKind::Image` covers both forms (`PM/syntax/mod.rs:146-147`). Embed tails `|500]]` and
  `#crop]]` are a `WikiTail` marker (`:192`); tests `PM/syntax/tests.rs:193-200`. `<img>` is only `HtmlInline`
  (`:158`), with no attributes parsed.
- **Resolving:** URLs are `Remote`, not loaded. Otherwise the target is percent-decoded and `file://` stripped.
  A Markdown link is looked for next to the note, then from the root; a wiki link from the root, then next to
  the note. Then a by-name lookup of every image under the root, lowercased (`Names::scan`, 20,000-entry walk,
  `P/images.rs:108-169`). It never rewrites a link (`:11-12`).
- **Showing:** only the image nearest the caret on the caret's line is shown, as an overlay under that line
  (`update_preview`, `P/pad.rs:1705-1765`, painted by `paint_image_preview` `:2747`).
  - Decoding runs off the UI thread through `background_spawn` (`:1777-1802`), at a 1,600 px long side
    (`P/images.rs:30-32`, `:232-260`). Each decode also makes a 12×12-block mosaic for private mode
    (`:225-228`).
  - The GPU texture is freed with `window.drop_image` when the preview goes (`:1767-1775`).
  - The name list is refreshed when 10 s old and something is missing (`NAMES_FRESH`, `P/pad.rs:146`). There is
    no file watcher in the workspace (grep for `notify::`/`FSEvent`: none).
- **Formats:** `EXTENSIONS` lists `heic` and `svg` (`P/images.rs:23-25`), but the `image` crate is built without
  them (`crates/pile/Cargo.toml:25`). Such files are accepted on drop and then fail to decode ("Can't show this
  image") [INFERENCE from code]. Sahil's `assets/` has none: 63 PNG and 1 JPEG.

### 2.2 Paste and drop: where files go (row 30; row 99 stays N/A for pile-editor)

- **Drop:** pile's page `div` `on_drop` (`P/pad.rs:3188-3190`) calls `drop_files` (`:1826-1855`). Image files
  are copied to `<root>/assets/<first 16 hex of BLAKE3>.<ext>` (`images::store`, `P/images.rs:171-188`): written
  atomically, deduplicated by content, `jpeg→jpg`, `tif→tiff`. Other files: "Only images can be dropped into a
  note for now."
- **Paste:** `capture_action(Paste)` (`P/pad.rs:2927-2931`) calls `paste_images` (`:1858-1904`). Finder-copied
  files are treated as a drop. Clipboard image data (a screenshot, "Copy Image") is stored the same way, with alt
  `image`. A browser's lone URL string beside an image doesn't count as text.
- **The link:** `![<file stem>](<path relative to the note>)`, in `<…>` if the path has spaces
  (`P/images.rs:196-201`). Example: `![Screenshot …](../assets/c140f66586d69f9f.png)` from `days/`.
- **Insertion:** at the caret if its line is blank, else on new lines after it. It is one transaction with the
  selection at the end of the inserted source, `Input::Paste` (`P/pad.rs:1907-1945`). **Row 30 holds by
  construction** (`end..end`, `:1936-1940`); E6 only needs the gate test.
- **Not done:** inserting at the **drop point** (Typora does). It needs a public `position_at(window point)` on
  `MarkdownEditor`. The element's hit-test is private (`ED/element.rs:300-333` → `ed.mouse_down`). That's a small
  E6 addition if wanted; the PLAN doesn't ask for it.

### 2.3 `ImageSource` (D18: "async, returns size and pixels")

pile-editor does no I/O and no path resolution. The host owns `images::resolve`:

```rust
pub struct ImageRef<'a> { pub target: &'a str, pub wiki: bool }   // as written (row 108: never rewritten)
pub enum ImageInfo { Size { width: u32, height: u32 }, Missing(SharedString), Remote(SharedString) }
pub trait ImageSource: Send + Sync + 'static {
    fn info(&self, r: ImageRef) -> ImageInfo;                                            // header only
    fn load(&self, r: ImageRef, max: Size<u32>, private: bool) -> Result<Arc<RenderImage>, SharedString>;
}
```

- **Both calls run off the UI thread.** A test source that records its thread proves it.
- **Cost (measured on the 64 files in `~/Pile/assets`, image 0.25.10 with pile's features, release):**

  | Step | p50 | p99 | max |
  |---|---|---|---|
  | Header dimensions (`into_dimensions`) | 0.19 ms | 0.95 ms | — |
  | Full decode | 2.2 ms | 12.1 ms | 22 ms |
  | Thumbnail to 1,600 px and RGBA | 0.1 ms | 14.4 ms | — |

  Median image 0.99 Mpx, max 5.65 Mpx. **Held decoded at 1,600 px, all 64 come to 198 MB.**
- **Decoding and caching:**
  - Decode at the **drawn size × the window's scale factor**, not a fixed 1,600.
  - Keep an LRU of `Arc<RenderImage>` by `(path, mtime, size)` under a byte budget [INFERENCE: ~64 MB], covering
    the visible blocks plus a margin. Call `window.drop_image` on eviction, as `clear_preview` does.
  - Sizes go in a separate small cache (a few bytes each), so heights stay exact after an image's pixels are
    evicted.
- **Private mode (D25):** `load(…, private: true)` returns the mosaic (`P/images.rs:206-208`).

### 2.4 Layout: an image row widget under its line (proposal; finding 6)

- **Structure (parse only):**
  - Each line holding one or more image references (`SpanKind::Image`, or an `<img>` `HtmlInline` with `src`)
    gets an image **slot** right after the line's unit in `BlockLayout.slots`.
  - The slot has no shaped text and no caret stops, like a rule (`has_stops`, `ED/layout.rs:163-166`).
  - Its height is the image rows' height plus padding.
  - Several images on a line are laid side by side while they fit the column, then wrap (Typora's two `<img>` on
    adjacent lines: `notes-corpus.md:100`, `:234`).
- **Heights:**
  - Until `info` returns, the slot uses an estimate: `min(column, 480 pt) × 9/16` [INFERENCE: placeholder ratio]
    via the oracle, like `estimate` (`ED/layout.rs:875-883`).
  - When the size arrives, the slot is measured and the heightmap/anchor takes the change (D12), so the caret's
    line doesn't move.
  - A known size never waits on pixels.
- **Size rules** [INFERENCE: proposal; Typora and Obsidian draw 1 image px = 1 CSS px, capped to the column]:
  - Default: the natural size in points, capped to the column width, aspect kept.
  - `![[x.png|500]]`: 500 pt wide. `|500x300`: both dimensions.
  - `<img width=… height=…>`: px are points, `%` of the column. `style="zoom:50%"`: half the natural size
    (`notes-corpus.md:228`, `:257`).
  - The PLAN should state this rule, because Retina screenshots then show at twice their on-screen size.
- **The line itself (D10 unchanged):** outside reveal, markers and the destination are hidden, so the line shows
  the alt text as a caption (`Screenshot … PM`), or the file name for `![[…]]` (today's `Role::Image`).
  - With the caret in the span the full source shows, which may rewrap that line (D10 allows this). The image
    row stays, so no block height depends on the caret (I4).
  - `![](x.png)` alone on its line leaves an empty caption row. Collapsing it would remove the only caret stop
    for editing that image, so keep it. **Needs a decision.**
- **Caret (rows 18, 40 for images):** ←/→ walk the visible graphemes of the line, as D11 requires. ↑/↓ cross the
  image row in one step: `unit_at_y` scans past units without stops (`ED/layout.rs:532-557`).
  - A click on the image puts the caret at the end of its span, so D10 reveals that span's source.
  - Under this design, the gate wording "→/← step over an image in one stop" should become: "↑/↓ cross an image
    in one stop, and →/← never land inside hidden source".
- **Inline atoms (`LineFragment::Element`):** not needed for images. `e3/gpui.md:202-221` keeps the
  placeholder-glyph route for inline math.
- **Painting:** at the slot's rect, after text (`e3/gpui.md:262-269`), with `window.paint_image`. In source mode
  (D18), images still draw under their lines [INFERENCE]; if Source should show no images, decide that.

### 2.5 Many, missing and remote images (rows 100, 101)

- **Many (row 100):**
  - Sahil's busiest page has 13 images (`days/2026-10-19.work.md`); pile's docs have one with 30.
  - Gate: 85 references to fixture PNGs. The first frame stays within D21's open budget (≤ 50 ms,
    `PLAN-editor.md:669`) and never calls `ImageSource` on the UI thread.
  - Only the visible slots request `info`/`load`. Others keep estimates until scrolled near.
  - 85 headers serially is ~16 ms at p50 (0.19 ms each), off the UI thread.
- **Missing (row 101):**
  - A fixed-height placeholder: one body row with "Image not found: <target>", muted.
  - It loads when the file appears. With no watcher, the host re-resolves `Missing` refs on window activation and
    after pile stores an image (`insert_images` already inserts into `Names`, `P/pad.rs:1920-1924`), through
    `editor.images_changed()` [INFERENCE: API name], which drops the size-cache entries of missing refs.
  - The gate test creates the file, then calls `images_changed`.
- **Remote:** a fixed-height placeholder "Image on the web, not loaded: <url>" (D24; `P/pad.rs` today).
  Second-Brain's 1,230 remote images would show this (`notes-corpus.md:24`). They aren't in `~/Pile` today.

### 2.6 Paths with `#fragment` (row 108)

- Typora writes `image.png#center` (`notes-corpus.md` §3.3; Typora 1.1/1.10).
- **In `ImageSource`'s resolver** (host side; editor bytes untouched):
  1. resolve the target as written (percent-decoded, `P/images.rs:148`);
  2. if that's missing and the **raw** target contains `#`, resolve the part before the first raw `#`.
- A literal `#` in a file name is written `%23`, which decoding turns back into `#` after the split. `?query` is
  the same case [INFERENCE].
- **Tests:** `![](image.png#center)` loads `image.png`; `![](a%23b.png)` loads `a#b.png`; the bytes are
  unchanged after a save.

## 3. Diagrams (D28) and math: in E6 vs deferred

### 3.1 Diagrams

- **In E6** (`PLAN-editor.md:1145-1146`, D28 `:839-861`):
  - mermaid fences only (9 in the corpus: 7 in pile docs, all flowchart or sequence);
  - caret out: the diagram alone, centred in a card; caret in: the code card with the diagram under it;
  - the scroll is anchored when the block grows: the deliberate I4 exception;
  - the last good render is kept;
  - the renderer is chosen *then*, from D28's numbers (merman +9.3 MB for 10 types; mermaid-rs-renderer 5–190
    ms per flowchart, size unmeasured), drawn through resvg, which is already in pile's lock (`Cargo.lock`
    `resvg`, `usvg`, via gpui).
- **Deferred or N/A:**
  - Typora's `sequence` and `flow` fences (not in D28);
  - export of diagrams (D27, E7);
  - a per-block view setting (D28: nothing stored);
  - remote and script content (D24, row 97 N/A).
- **Row 11 (`---` in Mermaid):** fence content is code, so pulldown never sees `---` as a rule or frontmatter.
  pile's frontmatter scan is at byte 0 only (`parsing.md:596`). The real case is Mermaid's own frontmatter
  (`---\ntitle: x\n---` as the diagram's first lines), which the renderer must accept. Gate: that fence renders,
  and its bytes are unchanged after open, edit elsewhere and save.
- **Row 113:** render on `background_spawn`, keyed by `(source hash, theme, width bucket)`.
  - A keystroke elsewhere never awaits it. A new render replaces the old one only when it lands.
  - Rasterise at the device scale on the same background task.
  - Cancel a superseded render by generation counter. Mermaid layout itself can't be interrupted [INFERENCE].
- **Row 98:** keep `last_good: Option<Arc<RenderImage>>` per block id.
  - On a parse error, keep painting it and show the error under it while the caret is in the block.
  - A block that never rendered shows its source (D28).

### 3.2 Math

- **In E6** (`PLAN-editor.md:1147-1150`): `$…$` by Typora's rule, `$$…$$` on lines with no blank between, and
  ```` ```math ```` fences, all through RaTeX. PLAN numbers: 160 expressions, median 0.11 ms, max 3.8 ms,
  +3.6 MB.
- **Out:** display math across blank lines (`PLAN-editor.md:881-883`); numbering and packages (row 93 N/A);
  `\(…\)`/`\[…\]` (row 95 N/A).
- **Parse work:** turn on `Options::ENABLE_MATH` (`PM/syntax/ingest.rs:16-23`) and map `InlineMath`/`DisplayMath`
  to new span kinds instead of dropping them (`:481-482`). Then post-filter: an inline math span whose closing `$`
  is followed by an ASCII digit is text (Typora's rule; pulldown accepts `$x$5`, probe in §0.8).
  - Raw `<` inside math stays math: `$\frac{1}{3}n<v^2>\tau$` → one `InlineMath` (probe). `<sub>` beside math
    parses as HTML plus math (probe).
- **Inline math is the one true inline atom.** Use the `ConcealMap` placeholder route (`e3/gpui.md:211-219`):
  hide the source and shape one placeholder of the render's width.
  - **Open:** a render taller than the row. A unit has one `line_height` (`ED/layout.rs:936`, `:158-160`). Raise
    that unit's line height to fit its tallest render (parse plus render, not the caret, so I4 holds), or paint
    overflowing. **Needs a decision.**
- **Row 18 / row 40 for math:** D10 reveals the source when the head is on the span's closed range, so a caret
  arriving at its edge opens it, and the arrows then walk the source.
  - The gate "one stop each way" holds only if math is atomic (CM6 atomic ranges: arrows jump edge to edge, and
    entry is by click or ⌘↩), which contradicts D10 and E6's "the source shows while the caret is in it".
  - **Needs a decision:** reword the gate to "typing inside and right after `$…$` moves the caret by what was
    typed, and every stop is a visible grapheme", or make math an atom.
- **Row 90:** probe: `$$\na \\ b\n$$` reaches the renderer as `"\na \\\\ b\n"`. Gate: RaTeX draws two lines
  (KaTeX draws `\\` as a newline in display mode [INFERENCE: RaTeX "KaTeX-compatible"]).
- **Rows 91 and 92:** the last good render is kept per span, the same scheme as §3.1.
  - The render cache is keyed by source string, so 160 expressions re-render nothing on a keystroke elsewhere.
  - Gate: keystroke p99 within D21's 2 ms on a 160-expression page.
- **Row 94:** ```` ```math ```` is a code card whose language is `math`. It's rendered like `$$` with the source
  shown while the caret is inside, D28-style [INFERENCE: D28's split view, or reveal-in-place, needs choosing].

## 4. Tests

Code:
- `md decoration::tests::the_fence_info_word_reaches_the_highlighter_as_written`: `` ```Python title=x `` →
  `Some("Python")`, `` ```{.py} `` → `Some("{.py}")`; the highlighter fake records `lang` (row 88).
- `ed tests::a_highlight_result_colours_only_its_blocks_units`: a fake `Highlighter`; `shaped_units` grows by that
  block's code units only.
- `ed tests::highlighting_runs_off_the_ui_thread_and_the_block_shows_plain_until_it_lands`: the fake records its
  thread; the first frame has no class colours.
- `ed tests::typing_in_code_keeps_its_colours_mapped_until_the_new_result`: no frame paints plain between
  keystrokes.
- `ed tests::code_in_a_list_reaches_the_highlighter_without_its_prefix`.
- `ed tests::the_language_label_shows_while_the_caret_is_in_the_card`.
- `ed tests::with_line_numbers_a_resize_rewraps_and_the_numbers_follow_their_lines` (row 82).
- `ed tests::down_from_a_final_code_block_lands_on_an_empty_line_that_writes_nothing_until_typed_in` (row 139),
  in four cases: `` ```\n ``-terminated, no final line break, and a final table with and without `\n`. Typing
  `x` gives a paragraph (reparse kind), not a table row.
- In pile: syntect provider tests (aliases `sh`→bash, `py`, `golang`, `yml`; `text`/none → empty), a 3 KB p99
  block under 4 ms in a release bench.

Images:
- `ed tests::an_image_is_a_row_under_its_line_and_the_caret_never_changes_its_height`: the image row's height is
  the same with the caret on the span and off it.
- `ed tests::up_and_down_cross_an_image_in_one_stop` and `left_right_never_stop_inside_hidden_image_source`
  (rows 18, 40, reworded).
- `ed tests::estimated_image_heights_are_replaced_without_moving_the_caret_line` (D12 anchor).
- `ed tests::image_source_is_never_called_on_the_ui_thread`.
- `ed bench/flow: a_page_of_85_images_opens_within_the_first_frame_budget` (row 100).
- `ed tests::a_missing_image_has_a_fixed_height_and_loads_when_it_appears` (row 101).
- `pile images::tests::a_fragment_after_the_path_still_finds_the_file`, `a_percent_encoded_hash_is_part_of_the_name`,
  `saving_never_rewrites_an_image_url` (row 108).
- `pile flows::after_a_dropped_or_pasted_image_the_caret_is_right_after_its_source` (row 30).
- `ed tests::obsidian_width_and_img_attributes_size_the_image`: `|500`, `|500x300`, `width=`, `height=`,
  `zoom:50%`.
- `ed tests::private_mode_draws_the_mosaic`.

Diagrams and math:
- `ed tests::a_mermaid_fence_with_frontmatter_renders_and_keeps_its_bytes` (row 11).
- `ed tests::a_diagram_render_never_blocks_a_keystroke` (row 113): a fake renderer that sleeps 200 ms; keystroke
  frames stay in budget.
- `ed tests::an_error_keeps_the_last_good_render_and_shows_the_error_while_inside` (rows 91, 98).
- `md syntax::tests::a_dollar_after_math_with_a_digit_is_text`: `$x$5` is text, `$x$ 5` math, `$5 and $10` text.
- `md syntax::tests::display_math_with_a_double_backslash_is_one_span` and a RaTeX render of two lines (row 90).
- `ed bench: a_keystroke_on_a_page_of_160_math_expressions_stays_in_budget` (row 92).
- `ed tests::a_math_fence_renders_like_display_math` (row 94).

## 5. Implementation order

1. **Decisions first** (none blocks 2–4):
   - line numbers as a `ViewConfig` flag;
   - the image size rule (§2.4);
   - the empty-caption row;
   - the rows 18/40 gate wording for math and images (§2.4, §3.2);
   - math rows taller than a line.
2. `CodeClass`, the `Highlighter` trait, `EditorStyle.code_classes` and a per-unit class key; background run, a
   cache, and mapping through changes; the language label; tests with a fake provider.
3. The trailing virtual paragraph (row 139), editor only.
4. pile's provider:
   - syntect `default-fancy` and default syntaxes, with preloaded common grammars and an alias table, and unlabelled
     or `text` fences plain;
   - first, the hand-labelled shell and unlabelled samples to confirm §1.4's reading;
   - only if those overturn it, the gpu-lexer port from `tree-model.js`.
5. Line numbers (if decided).
6. `ImageSource` (`info`/`load`) and pile's implementation over `images::resolve` with the `#fragment` fallback;
   a size cache and a decoded LRU with `drop_image`.
7. Image row slots in `BlockPlan`/`place`, estimates, measurement on `info`, painting, missing and remote
   placeholders, `images_changed`; then retire pile's `update_preview`/`paint_image_preview`
   (`P/pad.rs:1705-1802`, `:2747`) in the same change (clean cutover).
8. `<img>` attributes and the other inline HTML (D24, row 1).
9. Math: `ENABLE_MATH`, the digit post-filter, span kinds, RaTeX off-thread with a cache and last-good render;
   the inline atom via placeholder; `$$` and ```` ```math ````.
10. Diagrams: pick the renderer, then the D28 split view, the off-thread render and last-good.
