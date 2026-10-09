# Typora 1.14.10: styling, themes, preferences, shortcuts

> Kept from the 2026-10-09 study. The `/tmp/typora-lab/` prettified copies were scratch; regenerate them with
> `npx prettier@3` from `Typora.app/Contents/Resources/TypeMark/` to follow line references.

Sources (all read-only):
- Shipped CSS is minified on one line, so prettified copies are in `/tmp/typora-lab/css/{base,base-control,window,codemirror,megamenu}.css`. Line numbers below refer to those copies.
- `style/mac.css` and `style/themes/*.css` ship unminified. Line numbers refer to the originals in `/Applications/Typora.app/Contents/Resources/TypeMark/style/`.
- Preferences bundle prettified copy: `/tmp/typora-lab/prefs.pretty.js`.
- Editor JS: `/tmp/typora-lab/frame.pretty.js`.
- Native menu dump: `/tmp/typora-lab/menus.txt`. Produced by `/tmp/typora-lab/dump_menus.js`, a JXA script that reads the running Typora menus through System Events.
- Docs: `TypeMark/Docs/*.md`.

What each CSS file is for:
- **base.css**: rules shared by the editor and exported HTML/PDF (document typography).
- **base-control.css**: editor-only rules (live-preview hiding and revealing, focus mode, typewriter mode, the sidebar and its widgets).
- **window.css**: window chrome (title bar, `content` scroller, footer, media queries).
- **themes**: loaded after these files and override them.

---

## 1. Page geometry

### Base layer (no theme)
| What | Value | Where |
|---|---|---|
| Root font size | `html {font-size:14px}` | base.css:12-13 |
| Body line-height | `1.42857143` (20px at 14px) | base.css:38 |
| `#write` | `margin:0 auto; padding-top:36px; width:inherit` | base.css:61-71 |
| `#write` (editor) | `padding-left/right:30px; padding-bottom:70px; min-height:100vh; transition: .4s padding-top ease-out` | base-control.css:136-148 |
| Narrow window (≤500px) | `#write {padding-left/right:20px}` | base.css:100-108 |
| Block spacing | `p, h1-h6, .md-math-block, .md-rawblock {margin:1rem 0}` | base.css:192-203 |
| Scroller | `content` is absolute: `top:28px; bottom:25px` (25px leaves room for the footer/status bar) | window.css:121-134 |

**Base has no max-width.** The comfortable line length comes entirely from each theme's `#write {max-width}`, centred with `margin:0 auto`.

### Per-theme `#write` width and responsiveness
| Theme | Root size | max-width | ≥1400px | ≥1700/1800px | Padding | Source |
|---|---|---|---|---|---|---|
| github | 16px | 860px | 1024px | 1200px (≥1800) | `30px`, bottom `100px` | github.css:47-70 |
| night | 16px | 914px | 1024px | 1200px (≥1800) | inherits base 30px sides | night.css:32-62 |
| newsprint | 16px | 40em (=640px) | 914px | n/a | base | newsprint.css:58-92 |
| pixyll | 16px (`body` 1.5rem) | 914px | 1100px | 1200px (≥1700) | top `2rem` | pixyll.css:122-137, 325-327 |
| gothic | 16px | 914px | 1024px | n/a | base; `text-align:justify` | gothic.css:84-97 |
| whitey | **19px** | 960px | 1100px | n/a | `padding-top:40px; margin-bottom:2em` | whitey.css:1-29 |
| xydark (Sahil's) | n/a | 100ch | n/a | n/a | already studied | n/a |

How the width behaves:
- Width steps up at the 1400px and 1800px breakpoints, so a larger window gets a wider column. It does not grow continuously.
- Below max-width, the column fills the window minus 30px padding on each side.
- Pixyll is the only theme that also changes type size with window width: `48em` and `64em` breakpoints (pixyll.css:244-319).

### Sidebar (outline / files / search)
- Width: `--sidebar-width: 270px` (base-control.css:28), reduced to `240px` at `max-width:1000px` (window.css:799-806).
- User-resizable with a drag bar (`#typora-sidebar-resizer`, base-control.css:3335). Minimum width when resized is 160px (`Math.max(e,160)`, frame.pretty.js:21953). The chosen width is saved as `sidebarWidth` (frame.pretty.js:21895, 29711-29716).
- **It pushes the content; it does not overlay it.** Showing the sidebar adds `body.pin-outline` (frame.pretty.js:22059-22062). CSS then shifts the content: `.pin-outline content, .pin-outline titlebar {left: var(--sidebar-width)}` (base-control.css:2039-2043). Because `#write` is centred inside `content`, the column re-centres in the remaining space.
- Animation: `transition: left .3s` on the sidebar, title bar and footer (window.css:853-882).
- Narrow windows. The rules at window.css:846-852 and 1041-1048 are all scoped to `.typora-node`, the Windows/Linux build:
  - ≤590px: `.pin-outline #write` and the title bar/footer get `left:0`.
  - ≤500px: the pinned sidebar is `display:none`.
  - On macOS the push layout has no such breakpoints. At launch, if `window.innerWidth < 540`, the remembered `sidebarTab` is cleared, so the sidebar does not reopen (frame.pretty.js:32680). [INFERENCE] On a narrow Mac window the sidebar simply squeezes the text column.
- Hiding the sidebar removes `pin-outline` and saves `sidebar_tab: ""` (frame.pretty.js:22040-22053).

### Seamless window (Sahil: `use_seamless_window=1`)
- Preference "Window Style: Classic / Seamless". It is shown only on macOS < 26 (prefs.pretty.js:12597-12610). The 1.12 changelog notes the option was removed on macOS 26 (Change Log.md:49).
- Seamless mode adds `body.mac-seamless-mode`. The editor background runs under a transparent title bar, and everything is pushed down by `--title-bar-height`:
  - `--title-bar-height` is 20px, or 28px on `.mac-os-11` (base.css:7-11).
  - `.mac-seamless-mode content {margin-top: var(--title-bar-height)}` and `#write {min-height: calc(100vh - var(--title-bar-height))}` (base-control.css:2588-2599).
  - The sidebar gets `padding-top:20px`. The source view, search panel, quick open, modals and notifications are all offset the same way (base-control.css:1115-1150, 1184, 1274, 2257-2261).
- Themes colour the sidebar in seamless mode: github `.mac-seamless-mode #typora-sidebar {background: var(--side-bar-bg-color)}` (github.css:378-381).
- Gothic sets `--typora-center-window-title: true`. JS reads this variable and keeps the window title centred instead of shifting it right of the sidebar (gothic.css:53; frame.pretty.js:22066-22078).
- Classic (non-seamless) chrome: the `#top-titlebar` is a 24px drag region (window.css:48-58). The title is 12px grey and gets a `*` when the document is modified (window.css:80-103).

---

## 2. Typography per theme

### Body text
| Theme | Body font stack | Size | Line-height | Paragraph margin | Text colour / background |
|---|---|---|---|---|---|
| base | "Helvetica Neue", Helvetica, Arial, "Segoe UI Emoji", "SF Pro", sans-serif | 14px | 1.428 | 1rem top+bottom | #333 / #fff |
| github | "Open Sans", "Clear Sans", "Helvetica Neue", Helvetica, Arial… (bundled woff2) | 16px | 1.6 | `0.8em 0` (also blockquote, lists, tables) | rgb(51,51,51) / #fff |
| night | "Helvetica Neue", Helvetica, Arial… | 16px | 1.625rem (26px) | `0 0 1.5rem` | #b8bfc6 / #363B40 |
| newsprint | "PT Serif", "Times New Roman", Times, serif | 16px | 1.5em | bottom 1.5em | #1f0909 / #f3f2ee |
| pixyll | "Merriweather", "PT Serif", Georgia… (weight 300) | p 1.125rem; ≥48em 1.25rem | 1.5, then 1.8 at ≥48em | default | default |
| gothic | 'TeXGyreAdventor', "Century Gothic", "Didact Gothic"… (weight 300, justified) | 1rem | 1.75rem | `0 0 1.25rem` | #111 / #fcfcfc |
| whitey | "Vollkorn", Palatino, Times (justified, `hyphens:auto`) | 19px | `#write` 1.53 | top 0 | #333 / #fefefe |

Sources: base.css:12-20, 192-203; github.css:47-56, 166-173; night.css:32-45, 88-95, 242-257; newsprint.css:58-68; pixyll.css:89-118, 184-187, 266-271; gothic.css:65-91, 143-148; whitey.css:1-23, 80-86.

### Headings
| Theme | h1 | h2 | h3 | h4 | h5 / h6 | Weight / font / margins |
|---|---|---|---|---|---|---|
| base | 2rem | 1.8rem | 1.6rem | 1.4rem | 1.2 / 1rem | margin 1rem (base.css:174-203) |
| github | 2.25em, lh 1.2, `border-bottom:1px solid #eee` | 1.75em, lh 1.225, same border | 1.5em | 1.25em | 1em; h6 #777 | bold, lh 1.4, margin 1rem (github.css:77-160) |
| night | 2.5rem, lh 2.75rem, ls -1.5px, mt 2em, mb 1.5rem | 1.63rem bold, ls -1px | 1.17rem bold | 1.12rem, white | 0.97 / 0.93rem | "Lucida Grande", "Corbel"; normal weight; colour #DEDEDE (night.css:103-178, 391-393) |
| newsprint | 1.875em, normal weight, `border-bottom:1px solid #c5c5c5` | 1.3125em bold | 1.3125em normal | 1.125em | 1em | mt 2–2.67em, mb 1.5em, h2/h3 mb .75em (newsprint.css:130-176, 262-300) |
| pixyll | 3.25rem (≥48em), 4.498rem (≥64em), 2.827rem (<48em) | 2.298 / 2.29 / 1.999rem | 1.625 / 1.9 / 1.413rem | 1.3 / 1.591rem | n/a | "Lato", bold, lh 1.2, margin `1em 0 .5em` (pixyll.css:227-319) |
| gothic | UPPERCASE, centred, normal weight, lh 4rem, mt 4rem | UPPERCASE, centred, lh 3rem | normal weight | normal weight | 1.125rem / 1rem bold | TeXGyreAdventor, #111 (gothic.css:74-142) |
| whitey | 3em, normal weight, centred, mt 1.6em | centred, normal weight, 100px rule drawn by `h2:after` | italic, centred, mt 3em | n/a | n/a | (whitey.css:40-78) |

### Inline code, code fences, blockquote, lists, hr
| Theme | Monospace / size | Inline `code` | `.md-fences` | Blockquote | List indent | hr |
|---|---|---|---|---|---|---|
| base | `--monospace: "Lucida Console", Consolas, "Courier", monospace` | n/a | 0.9rem | `margin:1rem 0` | browser default | n/a |
| github | `--monospace`, 0.9em | bg #f3f4f4, `1px solid #e7eaed`, radius 3px, pad `0 2px` | bg #f8f8f8, same border, pad 8px/6px, margin 15px | `4px solid #dfe2e5`, pad `0 15px`, colour #777 | `padding-left:30px` | 2px bar #e7e7e7, margin 16px |
| night | Monaco, Consolas, "Andale Mono"…, 0.875em | `rgba(0,0,0,.05)`, pad `2px 5px` | bg #333, pad `10px 10px 10px 30px` | `2px solid #474d54`, pl 30px, ml 1.875rem, colour #9DA2A6 | 1.875rem | 2px #474d54, margin 24px |
| newsprint | .875em, lh 1.714em | bg #dadada | bg #dadada, ml 2em, mb 3em | italic, `5px solid #bababa`, ml 2em, colour #656565 | `0 0 1.5em 1.5em` | 1px bottom border |
| pixyll | Menlo, Monaco…; fences 1rem | colour #7a7a7a | `1px solid #7a7a7a`, pad 1.125em | italic, `5px solid #7a7a7a`, pad 1.33em | n/a | n/a |
| gothic | 0.9em | `1px solid #ccc` | pad `.3em 1em`, margin `0 0 20px` | n/a | task list pl 2.125rem | n/a |
| whitey | Consolas, Menlo, Monaco; .9em | white bg | `1px solid #ddd`, ml 1em | `1px solid #ddd`, ml/pl 1em | ul `square`, pl 1.2em | 1px #ddd, margin 2em |

Sources: base.css:6, 290-299, 395-397, 541-546; github.css:166-209, 262-287; night.css:97-101, 311-366, 386-389; newsprint.css:190-260, 300-310; pixyll.css:192-216; gothic.css:235-256; whitey.css:87-144.

Code fence syntax colours:
- Light themes use `.cm-s-inner` from codemirror.css:27-98: keyword #708, string #a11, comment #a50, def #00f, number #164.
- Night overrides these further down night.css (between lines 534 and 812).
- Fence wrapping: `#write pre {white-space:pre-wrap}` by default. With "Auto wrap long lines" off, `#write.fences-no-line-wrapping pre` becomes `pre` (base.css:262-270; frame.pretty.js:32689).
- The language label `.md-lang` is #b4654d in github (github.css:387-389).

### Tables
| Theme | Borders | Cell padding | Header | Striping |
|---|---|---|---|---|
| base | `border-collapse:collapse; width:100%`; `td min-width:32px` | n/a | `th border-bottom:0` | none (base.css:226-237, 582-584) |
| github | `1px solid #dfe2e5` on th/td/tr | `6px 13px` | bold | `tr:nth-child(2n), thead {background:#f8f8f8}` (github.css:211-245) |
| night | `solid 1px #474d54` | `5px 10px` | th colour #DEDEDE | none (night.css:368-379, 429-433) |
| newsprint | none (collapse) | `.25em .25em .25em .4em` | **UPPERCASE**, bg #dadada | `tr:nth-child(even) {#e8e7e7}` (newsprint.css:212-235, 318-323) |
| pixyll | `border-top:1px solid #333`, thead bottom 2px | 12px | 2px bottom rule | none (pixyll.css:154-183) |
| gothic / whitey | `border-top:1px solid #ddd` (Bootstrap-like) | 8px | bold, `vertical-align:bottom` | none (gothic.css:208-234; whitey.css:149-175) |

Tables are wrapped in a `figure` with `overflow-x:auto`, so wide tables scroll horizontally instead of breaking the page (base.css:208-222).

### Task checkboxes
- Base: `.md-task-list-item {list-style-type:none}`. The input is absolutely positioned with `margin-left:-1.2em; margin-top:calc(1em - 10px)`, so it sits where the bullet would be (base.css:595-610).
- Github nudges it to `-1.3em` (github.css:254-256).
- Night draws its own box: `-webkit-appearance:none` with a `:before` 0.875rem bordered square, and a `√` (`\221A`) when checked (night.css:439-466, 919-923).
- Whitey shows a light-grey `√` that darkens when checked (whitey.css:181-199).

### Front matter (`pre.md-meta-block`)
- Base: `font-size:.8rem; background:#ccc; white-space:pre-wrap` (base.css:448-455).
- When empty it shows the placeholder "input YAML Front Matter." (base-control.css:1596-1599).
- github: `padding:1rem; font-size:85%; line-height:1.45; bg #f7f7f7; colour #777; radius 3px; margin-top:0` (github.css:304-313).
- night: transparent background, `border-bottom:1px dashed #ccc` (night.css:503-508).
- pixyll: full-bleed grey band. It uses `margin-top:-2010px; padding-top:2000px` so the block bleeds to the top edge, with 30px #f8f8f8 side borders (pixyll.css:329-348).

### Other recurring pieces
- **Selection**: `--select-text-bg-color` is #b5d6fc in base.css:4 and 50-57. window.css:3 overrides it to #dae3ea in the app. Night uses #4a89dc with white text (night.css:10, 273-278).
- **Caret**: github `.mac-os #write {caret-color: AccentColor}` follows the macOS accent colour (github.css:383-385). No other theme sets a caret colour.
- **Links**: github #4183C4, newsprint #065588, gothic #990000, whitey #2484c1. Night links are #e0e0e0, underlined, with `transition: all .2s`.
- **`mark`**: `#ff0` on black text. Night uses #D3D40E (base.css:640-643; night.css:416-418).
- **kbd**: keycap style with an inset shadow (base.css:550-563).
- **Alerts**: GitHub-style `.md-alert` with a 0.25em left border in per-type colours (base.css:899-939).

---

## 3. Live-preview CSS (how hidden markup is revealed)

The editor DOM wraps every inline construct in spans. The delimiters (`**`, `` ` ``, `[`, `](url)`) are `.md-meta`. Link and image source parts are `.md-content`. Both are hidden by default and shown only when the construct is "expanded".

| Rule | Effect | Source |
|---|---|---|
| `.md-meta {display:none; color: var(--md-char-color)}` with `--md-char-color: #c7c5c5` | Markers are hidden. When shown, they are pale grey. | base-control.css:2, 261-265 |
| `.md-content {display:none; color: var(--meta-content-color)}` with `#5b808d` | URL/source text is hidden. When shown, it is muted teal. | base-control.css:3, 256-260 |
| `.md-expand .md-meta, .md-expand .md-content, .md-empty .md-meta {display:inline; opacity:inherit; width:auto}` | Caret inside a span: JS adds `.md-expand` and the markers appear inline | base-control.css:198-206 |
| `.md-search-expand …{display:inline !important}` | Find also reveals the source of matches | base-control.css:207-215 |
| `.md-expand-on-selection .md-meta {display:inline}` | Markers show while a selection covers the span | base-control.css:225-230 |
| `.md-tmp-expand … {display:inline !important; letter-spacing:-100px}` | Markers are present in the DOM but collapsed to zero width (used for measuring/caret placement [INFERENCE]) | base-control.css:231-235 |
| `sub > .md-meta, sup > .md-meta {display:inline-block; width:0; opacity:0}` | Zero-width hidden markers | base-control.css:173-179 |
| `body.ty-on-copy .md-meta {display:inline-block; width:0; height:0; overflow:hidden}` | During copy, markers are put back in the DOM (invisibly) so the copied text keeps its Markdown | base-control.css:190-197 |
| `.md-raw-inline, .md-tag, .md-linebreak-mark {font-family: var(--monospace); opacity:.6}`; `.md-raw-inline.md-meta {opacity:.8}` | Raw inline HTML is shown as dimmed monospace | base-control.css:290-302 |
| `h1 .md-tag … {opacity:.35}` | Inline HTML tags inside headings are fainter still | base-control.css:341-349 |
| `.md-link-title {opacity:.8; font-style:italic}` | Link title | base-control.css:350-354 |
| `.md-url {text-decoration:underline}` | Bare URL | base-control.css:270-273 |
| `[md-inline="linebreak"] > .md-linebreak-mark:before {content:"↓"}` | Visible `<br>` arrow glyph | base-control.css:274-276 |
| `.hide-br-and-line-break .md-br-content {opacity:0; font-size:.1px}`, but `.md-expand` restores `opacity:.8` | `<br/>` is invisible until the caret enters it | base-control.css:277-311 |
| `.md-expand mark .md-meta {opacity:.3 !important}` | `==` markers are very faint inside a highlight | base.css:650-655 |
| `.md-focus .md-expand > img {display:none}` | While editing an image's source, the image is hidden and only the `![](…)` text shows | base-control.css:253-255 |
| `.md-image > .md-meta` colour #5b469b with a picture icon `:before`; `.md-image.md-img-loaded:not(.md-expand) > .md-meta {display:none}` | Image syntax appears only while the image is being edited | base-control.css:702-802 |
| `h3.md-focus:before … h6.md-focus:before {content:"h3"; font-size:9px; border:1px solid; border-radius:3px; left:-1.64rem; color: var(--heading-char-color)}` | Focused h3–h6 show a small level badge in the left margin. h1/h2 rely on size alone. | base-control.css:1728-1765 |
| `h1.md-focus .md-attr` etc. `{display:inline; color: var(--md-char-color)}` | Heading `{#id}` attributes appear on focus | base-control.css:2105-2115 |
| `.md-def-name:before {content:"["}`, `:after {content:"] :"}`, placeholders such as "input link url here" | Link-reference and footnote definitions are drawn as a mini form | base-control.css:929-1025 |
| `.md-toc-content:empty:before {content:"[TOC]"}`; `.md-toc:focus .md-toc-content {border: dashed 1px}` | TOC block gets a dashed outline on focus | base-control.css:1820-1866 |
| `.md-rawblock:hover > .md-rawblock-tooltip` with a 0.5s `showRawBlockTooltip` animation and bg `--rawblock-edit-panel-bd` | HTML and math blocks fade in a small edit toolbar on hover | base-control.css:3549-3567 |
| `#write h1:empty:after, .md-p:empty:after {content:"\200B"}` | Empty blocks keep a line height, so the caret never collapses | base-control.css:162-172 |
| `.md-fences-advanced:not(.md-focus) .CodeMirror {display:none}` | Mermaid and math code is hidden and only the diagram shows until you click in | base-control.css:630-632 |

Mechanism, in JS:
- On caret movement, JS adds `md-expand` to the inline span under the caret and `md-focus` to the closest block `[cid]`. It also marks the enclosing `li`/`tr` as `md-focus-container` (frame.pretty.js:6604-6629).
- "Display source for simple blocks (headings, etc.) on focus" (`auto_expand_block`, default off) extends the same reveal to block markers such as `#` (prefs.pretty.js:15115-15122).

Feel: raw markup appears only around the caret, in pale grey (#c7c5c5). It is never coloured syntax. The document therefore always reads as rendered text, with just a light trace of source where you are editing.

---

## 4. Focus mode and typewriter mode

### Focus mode (`F8`, View → Focus Mode)
- JS: `enterFocusMode` adds `body.on-focus-mode` (frame.pretty.js:29621-29634).
- There is **no CSS transition**: the dimming switches on and off instantly. The highlighted block moves with the caret through `md-focus` / `md-focus-container`.
- Rules (base-control.css:2394-2447):
  - Every element inside a non-focused leaf block: `.on-focus-mode .md-end-block:not(.md-focus):not(.md-focus-container) * {color: var(--blur-text-color) !important}`, with `--blur-text-color: #c8c8c8` (base-control.css:4).
  - The focused block: `.on-focus-mode .md-focus, .md-focus-container {color: var(--text-color)}`.
  - Non-focused list items: `li[cid]:not(.md-focus-container) {color: blur}`, which dims bullets and numbers too.
  - Images and checkboxes outside focus: `opacity:.2`. `#write img, svg` get `opacity:.3`, restored to 1 inside `.md-focus`.
  - Code blocks: a CodeMirror that does not have focus is fully blurred. Inside the focused fence, **only the active line** stays bright (`.CodeMirror-code > :not(.CodeMirror-activeline) *` is blurred). Source Code Mode does the same, line by line.
- Granularity: one leaf block, i.e. a paragraph, a list item, or a table row (`tr.md-end-block`). It is not a sentence.
- Theme overrides:
  - night uses blur colour #686868 and makes the focused block #fff (night.css:813-839).
  - github fades the blockquote border to `rgba(85,85,85,.12)` (github.css:370-373).
- Toolbar/footer buttons turn #1868ad while the mode is active (window.css:757-766).

### Typewriter mode (`F9`)
- `body.ty-on-typewriter-mode`. 100ms after it is enabled, JS writes an injected `<style id="write-style">` (frame.pretty.js:29282-29301):
  ```css
  #write { padding-top: (H - lineH)/2 - lineH px; padding-bottom: 0; }
  #write:after { height: (H - lineH)/2 + lineH px; }
  ```
  `H` is the height of `content`.
- This padding means even the first and last lines can sit at mid-screen. JS then calls `selection.typeWriterScroll`, which keeps the caret line centred on every edit.
- The `#write {transition:.4s padding-top ease-out}` rule (base-control.css:147) makes entering and leaving the mode slide smoothly.
- CSS fallback `#write.typewriter-mode {padding-top:50% !important}` (base-control.css:153-155).
- First and last blocks lose their outer margin in this mode (base-control.css:2434-2439).
- Preference "Always keep caret in middle of screen when typewriter mode is enabled" (`no_mid_caret`, inverted; default on) and a "Turn off Typewriter / Focus Mode" button (prefs.pretty.js:15218-15243).
- Leaving the mode empties `#write-style` and calls `scrollAdjust()` (frame.pretty.js:29302-29305).

---

## 5. Theme system

How themes are structured:
- One `.css` file per theme in the theme folder, plus an optional same-named folder for fonts and images (`github/`, `night/`, …).
- The Themes menu lists every `.css` file in the folder (Custom Themes.md:3-15).
- `base.user.css` applies to all themes, and `{theme}.user.css` to one theme. These survive updates, while edits to the built-in files are overwritten (Custom Themes.md:33-38).
- Fonts can be bundled as `@font-face` with a relative `url('./fonts/…')` (Custom Font.md:31-55).
- `@include-when-export url(...)` is a Typora-specific directive that loads web fonts only in exported HTML (github.css:6).
- Load order: base.css → base-control.css → window.css → mac.css → theme.
- Themes override both plain selectors and variables. Themes also restyle the editor chrome (quick open, sidebar, preferences window, scrollbars). Night spends most of its 1035 lines on this (night.css:468-1035).

### CSS variables a theme can set
| Variable | Default | Purpose | Defined at |
|---|---|---|---|
| `--bg-color` | #ffffff | Page and control background | base.css:2 |
| `--text-color` | #333333 | Body text and controls | base.css:3 |
| `--select-text-bg-color` | #b5d6fc (window.css: #dae3ea) | Selection background | base.css:4, window.css:3 |
| `--select-text-font-color` | auto | Selection text colour | base.css:5 |
| `--monospace` | "Lucida Console", Consolas, Courier | Code font | base.css:6 |
| `--title-bar-height` | 20px (28px on macOS 11+) | Seamless offset | base.css:7-11 |
| `--md-char-color` | #c7c5c5 | Revealed markdown markers | base-control.css:2 |
| `--meta-content-color` | #5b808d | Revealed URL/source text | base-control.css:3 |
| `--blur-text-color` | #c8c8c8 | Focus-mode dimmed text | base-control.css:4 |
| `--heading-char-color` | #ddd | h3–h6 badge | base-control.css:14 |
| `--drag-placeholder-color` | #c7c5c5 | Drag and drop | base-control.css:5 |
| `--panel-border-color` | #777 | Diagram and TOC edit borders | base-control.css:6 |
| `--table-border-color` | #ccc | Table editor | base-control.css:8 |
| `--primary-color`, `--primary-btn-border-color`, `--primary-btn-text-color` | #428bca, #285e8e, #fff | Buttons | base-control.css:9-11 |
| `--search-select-bg-color`, `--search-select-text-color` | #000, #fff | Current find hit | base-control.css:12-13 |
| `--active-toggle-btn-color` | #ddd | Toggle buttons | base-control.css:7 |
| `--color-popover-bg-color` | #fafafa | Popovers | base-control.css:15 |
| `--control-text-color`, `--control-text-hover-color` | `var(--text-color)` | Sidebar, footer and menu text | base-control.css:16-17 |
| `--window-border` | `1px solid #e9e9e9` | Window border | base-control.css:18 |
| `--window-border-color` | rgba(217,217,217) | Border; transparent when fullscreen or maximised | window.css:4-9 |
| `--active-file-bg-color`, `--active-file-text-color`, `--active-file-border-color` | #eee, inherit, #777 | Selected file in tree/list | base-control.css:19-21 |
| `--focus-ring-color` | #6eace2 | Focused hr etc. | base-control.css:22 |
| `--side-bar-bg-color` | `var(--bg-color)` (#fafafa in window.css) | Sidebar | base-control.css:23, window.css:2 |
| `--item-hover-bg-color`, `--item-hover-text-color` | rgba(229,229,229,.59), inherit | Hover rows | base-control.css:24-25 |
| `--sidebar-width` | 270px | Sidebar width (JS overrides it from the user's drag) | base-control.css:28 |
| `--rawblock-edit-panel-bd` | #f5f6f7 | HTML/math block toolbar | base-control.css:29 |
| `--typora-center-window-title` | unset | `true` keeps the title centred when the sidebar opens | gothic.css:53 |
| `--node-fill` | n/a | Mermaid start-state fill | base.css:690 |

### Light and dark pairing
- Prefs offer "Theme", a separate "Dark Theme", and the checkbox "Use separate theme in dark mode" (`useSeparateDarkTheme`, macOS ≥10.15) (prefs.pretty.js:12840-12926).
- Sahil's setup: `theme=Github`, `darkTheme=Night`, `useSeparateDarkTheme=1`.
- Themes are not variants of one file. Night is a full standalone theme that redefines the `:root` variables (night.css:5-30) and many selectors.

### Sahil's installed themes
Folder: `~/Library/Application Support/abnerworks.Typora/themes`:
- Readme.md
- github.css + github/
- gothic.css + gothic/
- newsprint.css + newsprint/
- night.css + night/
- pixyll.css + pixyll/
- whitey.css

These are the built-ins only (same set as `TypeMark/style/themes`). There is no xydark and no `*.user.css` in the folder right now.

---

## 6. Preferences (every user-facing option)

Where defaults come from:
- The JS defaults are `DEFAULT_OPTIONS` (frame.pretty.js:32564-32650). Labels and keys come from prefs.pretty.js.
- [INFERENCE] On macOS the native side may supply its own defaults for some keys. `defaults read` only lists keys the user has changed, so Sahil's explicit settings are the ones in Section 0 of the brief.

Panels: General, Files, Editor, Image, Markdown, Appearance, Export.

### Editor (prefs.pretty.js:15070-15245, 1064-1158)
| Option (key) | Default | What it does |
|---|---|---|
| Indent Size on Save (`indentSize`: Auto/2/3/4/5/Tab) | 2 | Indent written to the file for lists/quotes created via menu or hybrid editing |
| Pretty indentation (`prettyIndent`) | off | Aligns nested list content to the marker width |
| Auto pair brackets and quotes (`no_pairing_match`, inverted) | on | Typing `(`, `[`, `"` inserts the closer |
| Auto pair common Markdown syntax (`match_pari_markdown` → `autoPairExtendSymbol`) | off | Also pairs `*`, `_`, `` ` ``, `~` etc. (frame.pretty.js:32581; prefs.pretty.js:17081) |
| Enable autocomplete for Emojis (`noEmojiAutoComplete`, inverted) | on | `:smi` pops an emoji picker (added in 1.11) |
| Display source for simple blocks on focus (`auto_expand_block`) | off | Reveals `#` etc. on the focused heading |
| Copy Markdown source as plain text (`copy_markdown_by_default`) | off (Sahil: on) | ⌘C puts Markdown on the plain-text pasteboard; otherwise HTML only |
| Line-wise copy/cut (`lineWiseCopyCut`) | off | ⌘C/⌘X with no selection takes the whole line |
| Default Line Ending (`line_ending_crlf`) | LF | Windows/Linux only. On Mac it is set from Edit → Line Endings. |
| Spell Check (`preset_spell_check`) | auto | Windows/Linux only. Mac uses system spelling from the Edit menu. |
| Typewriter: keep caret in middle (`no_mid_caret`, inverted) | on | See §4 |

### Markdown (prefs.pretty.js:15247-15931; "applied after restart", since 1.13 a reload button appears instead)
| Option | Default | What it does |
|---|---|---|
| Strict Mode (`strict_mode`) | off (Sahil: on) | CommonMark/GFM-strict parsing, e.g. `#heading` without a space is not a heading |
| Heading style (`heading_style`) | atx `#` | atx, atx with closing `#`, or setext `===` when serialising |
| Unordered list marker (`ul_style`) | `-` | `-`, `+` or `*` |
| Ordered list numbering (`ol_style`) | 1. 2. 3. | Or 1. 1. 1. |
| Auto Links (`noAutoLink`, inverted) | on | Bare URLs become links |
| Inline Math `$…$` (`enable_inline_math`) | JS default on (Sahil: 0) | |
| LaTeX delimiters `\( \) \[ \]` (`noLegacyMath`, inverted) | on | |
| Code block math ` ```math ` (`gitlabMath`) | on | |
| Physics package (`allowPhysicsConflict`) | off | |
| Legacy inline math parsing | off | |
| Equation numbering (`auto_numbering_for_math`) | none | none, AMS rules, or all equations |
| Math copy format (`mathFormatOnCopy`) | svg | Rendered SVG or LaTeX source |
| Subscript `~x~`, Superscript `^x^`, Highlight `==x==` | off | |
| GitHub Style Alert (`enableAlert`) | on | `> [!NOTE]` callouts |
| Diagrams (`enable_diagram`) | off (JS default) | Sequence, flowchart and mermaid |
| Smart Punctuation (`SmartyPantsOnRendering`) | Convert on Input | Or convert only when rendering, which leaves the file untouched |
| Smart Quotes (`smartQuote`) plus quote pairs (`userQuotesArray`) | off; “” ‘’ | Locale-specific pairs such as „“ |
| Smart Dashes (`smartDash`), `twoHyphensToEm` | off | `--` → en dash and `---` → em dash, or both → em dash |
| Remap Unicode Punctuation on Parse (`remapPunctuation`) | off | Treats `》` as `>`, etc. (CJK input) |
| Code fences: line numbers (`show_line_numbers_for_fence`) | off | |
| Auto wrap long lines (`no_line_wrapping`, inverted) | on | |
| Shift+Tab auto-indents selected code (`shiftTabAutoIndent`) | off (Shift+Tab outdents) | |
| Code indent size (`codeIndentSize`) | 4 | |
| Default code language (`defaultCodeLang`, with `__LAST` = last used) and when to apply it (`defaultCodeLangOption`) | none; via Markdown | |
| Indent first line of paragraphs (`indentFirstLine`) | off | `#write.first-line-indent p {text-indent:2em}` (base.css:72-81) |
| Visible `<br/>` (`hideBrAndLineBreak`, inverted) | visible | |
| Single line breaks in editor (`ignoreLineBreak`) | preserve | Preserve, or ignore sequential whitespace and single line breaks (`.ignore-line-break` CSS, base-control.css:287, 326-335) |
| …on export (`preLinebreakOnExport`) | ignore (Sahil: preserve) | Same choice, applied to export |

### Image (prefs.pretty.js:11896-12320)
| Option | Default | What it does |
|---|---|---|
| When Insert… (`image_save_location`) | No special action | Other choices: copy to `./`, `./assets`, `./${filename}.assets`, a custom folder, or upload. TextBundle is dev-only. |
| Apply rules to local images (`no_image_move_for_local`, inverted) | on | |
| Apply rules to online images (`apply_image_move_for_web`) | off | Downloads remote images |
| Allow upload based on YAML (`allow_image_upload`) | off in UI | `typora-copy-images-to: upload` in front matter |
| Use relative path if possible (`use_relative_path_for_img`) | off | |
| Add `./` for relative path (`relativePathWithDot`) | off | |
| Auto escape image URL (`autoEscapeImageURL`) | off | Space → `%20` |
| Image uploader (`image_uploader`) | n/a | iPic, uPic, Picsee, PicGo (app or CLI), PicList, custom command |

### Appearance (prefs.pretty.js:12595-12930)
| Option | Default | What it does |
|---|---|---|
| Window Style (`use_seamless_window`) | n/a (Sahil: Seamless) | Classic or Seamless title bar; macOS < 26 |
| Font Size (`useCustomFontSize`, `customFontSize`) | theme | Sets `html` font-size inline (frame.pretty.js:32681-32683). Everything in rem/em scales with it. |
| Zoom (`zoomFactor` 50–200%) and zoom by ⌘+wheel (`zoomByMouse`) | 100%, off | |
| Always Show Word Count (`always_show_wordcount`) / Show status bar (`showStatusBar`) | off | Otherwise the footer appears on hover |
| Reading speed (`wordsPerMinute`) | 382 | For reading-time estimates |
| Show editor toolbar (`showToolbar`) | off | Added in 1.14 |
| Theme / Dark Theme / Use separate theme in dark mode | Github / – / off | Buttons: Open Theme Folder, Get Themes |

### Files (prefs.pretty.js:16169-16340)
| Option | Default | What it does |
|---|---|---|
| On Launch (`restoreWhenLaunch`) | Open new file | Or restore folders, restore files+folders, or open a pinned folder |
| Collapsible Outline on Left Panel (`can_collapse_outline_panel`) | off | Outline nodes get expanders |
| Default extension (`defaultExtension`) | .md | .markdown, .text, … |
| Auto Save (`enableAutoSave`) | Windows/Linux only | On Mac, autosave is always on through the macOS document model (Auto Save….md:5) |
| Save without asking when switching files in the side panel (`save_file_on_switch`) | Mac on [INFERENCE from `window.isMac &&` at prefs.pretty.js:16231-16233] | |
| Recover Unsaved Drafts | button | |
| Record recent files (`noRecentFiles`, inverted) | on | |
| Dropping a folder / file / importable file (`actionWhenDrop*`) | Open in Typora / Open / Import | Alternative: insert a link |
| Show hidden files (`showHiddenFiles`), plus tree/library filter mode and globs | off; supported files | Added in 1.14 |

### General (prefs.pretty.js:14839-15062)
- Quit when last window closes (`quitAfterWindowClose`)
- Language
- Check updates automatically / dev channel
- Custom Shortcut Keys (link)
- Reset dialog warnings
- Enable Debug (`WebKitDeveloperExtras`)
- Send anonymous usage
- Open/Reset Advanced Settings

### Export
Per-format panels: PDF (page size, margins, header/footer), HTML, HTML without styles, Image, and pandoc formats. Each has an "After Export" section: open file, open folder, or run a command such as `pbcopy < "${outputPath}"` (prefs.pretty.js:14010-14100, 14560-14582).

---

## 7. Change Log (brief; full history is in `/tmp/typora-lab/releases.md`)

The bundled `Docs/Change Log.md` only covers 0.10 → 1.14. The 0.10 and 0.11 betas are links only (Change Log.md:433-439). The defining features (live preview, focus/typewriter modes, tables, math, diagrams, outline, file tree, quick open, themes) all predate it.

Defining items that do appear:
- 1.0: out of beta (Change Log.md:425-431)
- 1.3: regex find/replace with match counts
- 1.4: AMS equation numbering; multi-column alignment
- 1.6: "Files" preferences section; default code language
- 1.8: GitHub alerts
- 1.11: `Alt+↑/↓` to move rows/paragraphs, `\( \)` delimiters, emoji autocomplete toggle
- 1.13: Markdown settings apply without restart
- 1.14: editor toolbar, style context menu, file-tree keyboard navigation and filters

Recurring polish themes:
- Mermaid/MathJax upgrades in almost every release
- Paste fidelity (Google Docs, Apple Notes, ChatGPT math, WeChat)
- PDF export layout
- List/indent rendering fixes (1.11, 1.13, 1.14)
- Caret and selection fixes (1.4 "caret jump after inline math", 1.5.x "cursor when typing inside styled links", 1.7 "shift+arrow")
- Image path handling
- Security/XSS fixes

---

## 8. Default macOS shortcuts (from the live menu bar, `/tmp/typora-lab/menus.txt`)

Notes on the dump:
- Function-key glyphs: `F8` = Focus Mode, `F9` = Typewriter Mode.
- "Add Row Below" is ⌘↩ and "Delete Row" is ⇧⌘⌫, per Table Editing.md:34-38. The dump shows the key character as non-printable.
- Full Screen and Emoji use the 🌐 Globe key (🌐F, 🌐E).
- Any menu command can be rebound in System Settings → Keyboard → App Shortcuts (Custom Shortcut Keys.md:7-19).

**File**
| Shortcut | Command |
|---|---|
| ⌘N | New |
| ⌘T | New Tab |
| ⇧⌘N | New Window |
| ⌘O | Open |
| ⇧⌘O | Open Quickly |
| ⇧⌘T | Reopen Closed File |
| ⌘W | Close |
| ⌥⌘W | Close All |
| ⌘S | Save |
| ⌥⇧⌘S | Save As |
| ⇧⌘S | Duplicate |
| ⌃⌘P | Export PDF |
| ⌃⌘E | Export with Previous |
| ⇧⌘P | Page Setup |
| ⌘P | Print |
| ⌘, | Settings |

**Edit / clipboard**
| Shortcut | Command |
|---|---|
| ⌘Z | Undo |
| ⇧⌘Z | Redo |
| ⌘X / ⌘C / ⌘V | Cut / Copy / Paste |
| ⇧⌘C | Copy as Markdown |
| ⇧⌘V | Paste as Plain Text |
| ⌥⇧⌘V | Paste and Match Style |

**Selection and navigation**
| Shortcut | Command |
|---|---|
| ⌘A | Select All |
| ⌥⌘P | Select Paragraph/Block |
| ⌘L | Select Line/Sentence (also selects a table row) |
| ⌘E | Select Styled Scope / table cell |
| ⌘D | Select Word |
| ⌘↑ / ⌘↓ | Jump to Top / Bottom |
| ⌘J | Jump to Selection |
| ⌃A / ⌃E | Line Start / End |
| ⌥↑ / ⌥↓ | Move Row/Paragraph Up / Down |

**Delete ranges**
| Shortcut | Command |
|---|---|
| ⌥⇧⌘P | Delete Paragraph/Block |
| ⌥⇧⌘L | Delete Line/Sentence |
| ⌥⇧⌘E | Delete Styled Scope |
| ⇧⌘D | Delete Word |

**Find and spelling**
| Shortcut | Command |
|---|---|
| ⌘F | Find |
| ⌘G / ⇧⌘G | Find Next / Previous |
| ⌥⌘F | Find and Replace |
| ⌥⌘E | Replace Next |
| ⌘: | Show Spelling and Grammar |
| ⌘; | Check Document Now |

**Paragraph**
| Shortcut | Command |
|---|---|
| ⌘1…⌘6 | Heading 1–6 |
| ⌘0 | Paragraph |
| ⌘+ / ⌘- | Increase / Decrease Heading Level |
| ⌥⌘T | Insert Table |
| ⌘↩ | Add Row Below |
| ⇧⌘⌫ | Delete Row |
| ⌃⌘↑/↓/←/→ | Move Table Row / Column |
| ⌥⌘B | Math Block |
| ⌥⌘C | Code Fences |
| ⌥⌘Q | Quote |
| ⌥⌘O | Ordered List |
| ⌥⌘U | Unordered List |
| ⌥⌘X | Task List |
| ⌃X | Toggle Task Status |
| ⌘] / ⌘[ | Indent / Outdent list |
| ⌥⌘L | Link Reference |
| ⌥⌘R | Footnote |
| ⌥⌘- | Horizontal Line |

**Format**
| Shortcut | Command |
|---|---|
| ⌘B | Strong |
| ⌘I | Emphasis |
| ⌘U | Underline |
| ⌃` | Inline Code |
| ⌃⇧` | Strike |
| ⌃- | Comment |
| ⌘K | Hyperlink |
| ⌃⌘I | Insert Image |
| ⌘\ | Clear Format |

**View**
| Shortcut | Command |
|---|---|
| ⌘/ | Source Code Mode |
| F8 | Focus Mode |
| F9 | Typewriter Mode |
| ⇧⌘L | Toggle Sidebar |
| ⌃⌘1 / ⌃⌘2 / ⌃⌘3 | Outline / Articles / File Tree |
| ⇧⌘F | Search (global) |
| ⇧⌘\ | Show All Tabs |
| ⇧⌘0 | Actual Size |
| ⇧⌘= / ⇧⌘- | Zoom In / Out |
| 🌐F | Full Screen |

**Window**
| Shortcut | Command |
|---|---|
| ⌘M | Minimize |
| ⌥⌘M | Minimize All |
| ⌃⇥ / ⌃⇧⇥ | Next / Previous Tab |

**In-editor keys** (Quick Start.md:21-38; Table Editing.md:26-38)
- `Esc` triggers assistance: inline math preview, emoji completion.
- `⇧↩` inserts a soft line break.
- Typing a block trigger and pressing `↩` creates the block: `| a | b |` makes a table, `---`/`***` an hr, `[toc]` a TOC, and `---` at the top of the file opens front matter.
