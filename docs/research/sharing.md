# Sharing a note as a public link

Decided with Sahil, 2026-10-30. Built in `crates/pile-share` (rendering, images, the files of a share, publishing)
and `crates/pile/src/share.rs` + `share_sheet.rs` (Share's popover, Settings → Shared). The server
side (names, routes, headers) is `crates/pile-server`'s, agreed with it (§9). Earlier thinking: `sync-offering.md`
§4, `PLAN-roadmap.md:171-173`.

## 1. Decisions

| Question | Decision |
|---|---|
| Public or encrypted | Public pages first. An encrypted link (key after `#`) needs JavaScript in the page; it can come later as an option (§10). |
| Search engines | Told not to index, by default (`<meta name="robots" content="noindex, nofollow">` and the server's `X-Robots-Tag: noindex`). Opt-in per share: "Let search engines list it". |
| Link previews | Title and first lines (OpenGraph `og:title`, `og:description`, `twitter:card=summary`). No preview image. |
| Day pages | Shared like any note, stems too (Sahil, 2026-10-31: the day page is pile's spine, so nearly everything lives on one; refusing them made sharing nearly useless, a wall rather than a default, `PLAN-roadmap.md` principle 7). The popover says plainly what goes: "Anyone with the link can read this whole day." A day page's shared title is its date ("Saturday, 31 October 2026"), a stem's "<name> · <date>". A day's stems are offered under "Also share:" like linked notes, unticked; a stem's link back to its day works only if the day is shared. |
| Updating | Only when the user shares again (Update). Nothing republishes by itself. |
| Unsharing | Deletes, for good. The id is dead after; sharing again makes a new link. |
| Address | The user's own server: `https://<worker>.workers.dev/p/<id>/` now, a custom domain later as an option. Before a server, a folder (§3). |
| What a share holds | That note only. The sheet lists the notes it links to as checkboxes, all unticked; ticked ones become pages of their own. |
| Links to unshared notes | Plain text. |
| Images | Every image the note shows, re-encoded (§6). |
| Export as HTML | Not needed: the link is the point. (The folder publisher's output is a static site anyway.) |

## 2. What a share is

A share is files under `p/<id>/` in the pile's bucket, beside the pile's encrypted objects but never mixed with them:

| File | Holds | Public |
|---|---|---|
| `index.html` | The page: the note rendered, CSS inline, no JavaScript | Yes, at `<server>/p/<id>/` |
| `<32 hex>.jpg` / `.png` / `.gif` | Each image the page shows, named by the first 128 bits of its BLAKE3 hash | Yes |
| `manifest.json` | `{v, title, files, updated, index}`: what the share holds, so any device can list it and an update can tidy up. Nothing the page doesn't already show. | No (the server answers 404) |
| `indexable` | Empty; present while search engines may list it, so the server drops `noindex` without reading the manifest | No |
| `gone` | Written by the server alone on unshare: every address under the id answers 404 from then, forever | No |

The bucket itself is never public. The Worker serves `GET /p/<id>/` and `GET /p/<id>/<image>` without a signature;
everything else stays behind device signatures as before.

**What the device remembers** (`.pile/shares.json`, never synced, never published): for each share, the note's path,
the id, title, address, where it's published, whether it's indexable, when it was last shared. This is what makes
sharing a note again update the same page, and what lets Settings say which note a page is.

## 3. Where shares go

`share::place` picks the `Publisher` (`pile_share::Publisher`: `page_url`, `put`, `get`, `list`, `delete`,
`unshare`):

- **The pile syncs through pile's server** → `ServerPublisher` over `pile_sync::server::ServerStore`: names
  `p/<id>/<file>` through the signed object routes; the page is read at `<server>/p/<id>/`.
- **No server yet** → `FolderPublisher` at `.pile/shares/`, laid out exactly as the bucket (`p/<id>/index.html`).
  Its addresses are `file://` ones; the folder is a static site any host can serve. The sheet says where pages go
  ("a folder on this device (.pile/shares), until the pile has a server").

Order on share and update: new images, then `index.html`, then `manifest.json`, then the `indexable` marker put or
deleted, then images the page no longer shows deleted. A reader never sees a page whose pictures aren't up yet.
When several notes go together, linked ones go first so the main page's links work the moment it's up, and the
registry is saved after each, so a failure part-way leaves what's up updatable.

## 4. The id

128 bits from the system's random source (`getrandom`), written as 26 characters of lowercase RFC 4648 base32
(`a`–`z`, `2`–`7`, no padding; the last character's two spare bits must be zero, so each id has one spelling).
`pile_share::ShareId`.

- **Unguessable**: the link is the only way to the page. 2^128 ids; at a billion guesses a second, finding any one
  of a million shares takes ~10^16 years. The server never lists `p/` publicly.
- **Says nothing**: no note name, no date, no order, no device. Two shares of the same note on two servers are
  unrelated.
- **Fits the bucket's names** (`a-z0-9._-/`, `pile_protocol::names`), and is 6 characters shorter than hex.

## 5. Rendering: what the page shows

`pile_share::render_page(note, options, resolve)`:

- **Same parser as the editor.** `pile_markdown::events` (new) exposes the vendored pulldown-cmark with the exact
  options the editor's syntax parses with (`syntax::parser_options`), so bare markers (W2), lone dashes (W11),
  `==highlights==`, wiki links, GFM autolinks and math read as the page reads them. The editor's extras on top of
  the parse come from its `Syntax`'s spans: the inline HTML subset of D24 (`<mark>` in its colour, `<sub>`,
  `<sup>`, `<u>`, `<br>`, `<img>`), paired exactly as the editor pairs them (an unpaired tag stays source), and
  emails written bare. Soft line breaks show as breaks (`LineBreaks::Shown`, the editor's default).
- **Nothing the note writes becomes markup.** Every byte of text is escaped. Raw HTML other than the subset shows as
  the source it is, as in the editor; HTML comments are left out (they're often notes to oneself). Heading
  attributes are off. Links get through only as `http(s):`, `mailto:` or a shared note; `javascript:`, `file:`,
  `obsidian:` and other schemes are plain text. The server's CSP (`default-src 'none'; img-src 'self' data:;
  style-src 'self' 'unsafe-inline'; …`) would stop a script anyway.
- **Frontmatter is left out** (it's pile's metadata), and so is the note's path.
- **Title**: the note's file name without `.md`, as an `<h1>` unless the note opens with one.
- **Code**: coloured by pile's own highlighter (`code_highlight::Syntect`, the nine classes of `pile_editor`),
  in pile's code colours. Math shows as its TeX in italics (typesetting needs fonts or a script: later).
- **Task lists**: a drawn box; a done item's text muted and struck, not the items under it.
- **Tables**: scroll sideways on a phone rather than squash.

### Look

pile's page as the editor draws it (`pile::style`): paper `#FBFAF7` / ink `#1F1D1A` light, `#1B1A18` / `#E8E5DF`
dark, chosen by `prefers-color-scheme`; the accent only for links; 16 px at 1.65; headings bold on Typora's 2 / 1.5 /
1.25 em at 1.4; the column at most 854 px (pile's); 15 px and tighter margins under 600 px wide. A test in `pile`
(`share::tests::shared_pages_use_piles_colours`) holds `pile_share::page::LIGHT`/`DARK` to `Style`'s palette and
`pile_editor::code_colours`, so the two can't drift.

**Fonts: none embedded.** pile itself bundles no font (Iosevka if installed, else Menlo). The page asks for
`Iosevka, "Iosevka Term", ui-monospace, "SF Mono", Menlo, Consolas, "DejaVu Sans Mono", monospace`: SF Mono on an
iPhone or Mac, Consolas on Windows, DejaVu on Linux, Iosevka for anyone who has it. Embedding an Iosevka subset
(Latin, regular/bold/italic) is ~30–40 KB a weight as WOFF2, ~100 KB a page, three times the size of a typical
rendered note, for a monospace that looks much like the reader's own; and it needs a font pile doesn't ship.
Not worth it now. A typical page is 5–10 KB of HTML (CSS ~3.5 KB of it).

## 6. Images

Every image the note shows (Markdown images, `![[embeds]]`, `<img>` tags, a block of them) resolves as the page
resolves it (`images::resolve`: beside the note, from the root, by name) and goes through
`pile_share::images::prepare`:

- **Decoded and encoded again**, so only pixels go: no EXIF, no GPS position, no camera, no capture time. The
  original file name goes too (named by content hash). A phone photo is turned upright first (its orientation is
  only an EXIF tag).
- **Scaled to fit 1600 px** on the long side: twice the 854 px column for Retina screens, and what pile decodes
  previews at. A 12 MP phone photo (~3–5 MB) comes out ~200–400 KB.
- **JPEG q82 for photos** (JPEG sources; WebP/TIFF without transparency); **PNG for everything else**
  (screenshots, drawings, transparency), where JPEG would smear text.
- **GIF as it is** (to keep moving; the format has no place for a position) up to 4 MB; past that, its first frame.
- **Not shared**: SVG (can carry a script and would be served from the share's own origin), HEIC (no pure-Rust
  decoder; pile shows it as missing too), anything over 50 MP. The page shows the image's description instead, if
  it has one.
- **Web images** (`https://…`) are never fetched into a page or hotlinked (their host would see every reader, and
  the CSP allows only the share's own images): they show as a link.
- An embed's `|400` is its width; an embed's own file name is never used as its description.

## 7. Links

`pile_share::Resolve::note` is answered by `share.rs` with `links::resolve`, the same resolution the page uses for
⌘-click, so a link leads where it leads in pile:

| Written | Becomes |
|---|---|
| `[[Garden]]`, `[[notes/Garden]]`, `[garden](../notes/Garden.md)` to a shared note | `<a href="../<id>/">` |
| `[[Garden#Spring beds]]`, `[x](Garden.md#spring-beds)` | `../<id>/#spring-beds` (GitHub's slug; a slug's slug is itself, so both forms meet) |
| `[[#Spring beds]]`, `[x](#spring-beds)` in the same note | `#spring-beds` if the note has that heading, else plain text |
| `[[.work]]` (a stem: a note beside a day page) | resolved from the note, as in pile; `../<id>/` if the stem is shared, else plain text |
| `[[Oct 01, 2024]]` (Obsidian's day link) | that day page: `../<id>/` if it's shared, else plain text |
| `[[Garden#^block]]` | the note's top (a page has no block anchors) |
| A note not shared, or nothing | Plain text (its label) |
| `https://…`, `www.…`, an email | A link, with `rel="nofollow noopener noreferrer"` |

Headings get ids (`spring-beds`, then `spring-beds-1` …) so links into a page land.

A share links to another only if that one is shared at the moment it's rendered. Sharing B later doesn't change
A's page (A updates only when shared again); unsharing B leaves A's link answering 404 until A is updated.

## 8. What's public and what's not

| Public (anyone with the link, the server's host Cloudflare included) | Never leaves the device |
|---|---|
| The note's rendered text, its title (file name without `.md`) | The note's path and folder |
| The images it shows, re-encoded | Their file names, EXIF, GPS, original resolution |
| The notes ticked with it, each a page | Notes it links to that weren't ticked (their labels show as text; no address) |
| When the share was last made (the server knows anyway; in the manifest) | Frontmatter, line ages and who wrote what, history, threads and their cards, highlights' thread anchors, HTML comments |

Threads (questions to the agent and their cards) are never part of a page: they hang off the note from
`.pile/threads`, not its text, and they're conversations, not writing. Line ages and author colours are drawn by
the editor, not written in the note, so nothing carries them. If either is wanted later, it's a choice made in the
sheet, off by default.

The server never holds keys or readable text, **except shared pages**, which are public by the user's choice each
time: they're written in plain text precisely so anyone with the link can read them.

### The words

Share is a popover under the title bar's Share button (⌘⇧S, File → Share…; a compact sheet on the phone), one
size in every state (layout: `PLAN-v0-core-flows.md`, title bar). Not shared: **"Share this note"** (or **"Share
this day"**), **"Anyone with the link can read it."** (**"…this whole day."** on a day page), "Also share:" with
the notes it links to (unticked), "Let search engines list it" (off: the page asks them not to), and Share
("Sharing…" while it works). Shared: the link with a Copy button ("Copied"), the same options saying what's
published ("Also shared:"; a change waits for Update), "Shared · 5 min ago" or "Changed since shared" when the
note was saved or an option changed after its last share, then Update and Unshare…. Unshare asks once, in the
same place: "Unshare? The link stops working." A failure says "Couldn't share: …" with Try again. What a share carries and leaves out
(pictures without their names or places; frontmatter, history and threads stay here) is in this document, not
the popover. Settings → Shared: "Notes you shared as web pages. Anyone with a link can read its page,
Cloudflare included; Unshare deletes it."

## 9. Settings → Shared, and the server

**Settings → Shared** lists what the publisher holds (so a page shared from the phone shows on the Mac too, by the
title in its manifest), each with its address, the note it is when this device shared it, **Copy link** and
**Unshare** (asks once). Pages the publisher no longer holds are dropped from the registry when listed.

**Server interface** (agreed with the server's owner; `pile_protocol::names`, `pile_server::gateway`):

- Names: `p/<26 base32>/<file>`, file one of `index.html`, `manifest.json`, `indexable`, `<32 hex>.(jpg|png|gif|webp)`;
  `gone` server-only. Anything else under `p/` is refused. 8 MiB a file.
- Device (signed): `PUT /v1/o/p/<id>/<file>` (plain PUT replaces `index.html`, `manifest.json`, `indexable`; images
  are write-once), `GET`, `DELETE`, `GET /v1/list?prefix=p/`. Unshare: `DELETE /v1/shares/<id>`: the server writes
  `gone` first, then deletes the rest.
- Public: `GET|HEAD /p/<id>/` (the page) and `/p/<id>/<image>`; `/p/<id>` → 301; 404 "This page isn't shared." for
  anything missing or gone, and for the manifest and markers. Headers: `Content-Type` by extension, the CSP above,
  `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, `X-Robots-Tag: noindex` unless `indexable`,
  `Cache-Control: no-cache` with an `ETag` (so an update or an unshare shows at once). One R2 read per hit: well
  under the 5 ms free-tier CPU (`server-cpu.md`).

The client side is `ServerStore::{share_put, unshare, public_url}` (`crates/pile-sync/src/server.rs`), with the
`Store` trait's `get`, `list` and `delete`; tested end to end over HTTP against the native server
(`crates/pile-sync/tests/server.rs`).

## 10. Later

- **Encrypted links**: the page encrypted with a key in the URL's `#` part (never sent to the server), decrypted by
  a small script in the page. Breaks "no JavaScript" and link previews; an option per share, not the default.
- **A custom domain** for the server (`share.example.com`), then pages move with an Update.
- **Math** typeset (MathML from the TeX, no script), a **preview image** for link previews, a **"report this page"**
  link if pages are ever hosted for others (`sync-offering.md` §4.3).

## 11. Checks

- `cargo test -p pile-share`: rendering snapshots of tricky notes (`crates/pile-share/tests/snapshots/`: tables,
  task lists, code, highlights, links to shared and unshared notes, images, headings with links, Obsidian-style
  notes, a whole page), escaping, frontmatter, `noindex`, no script or outside fetch, previews, scans, slugs, ids,
  image metadata and orientation, publishing and unsharing in a folder.
- `cargo test -p pile share`: sharing in a scratch pile (images, linked notes linking to each other, update keeps
  the id, unshare deletes, day pages and stems shared with their dates as titles and stems offered, shares from
  elsewhere listed), and the colours test.
- Renders: shared pages in headless Chromium, light and dark, desktop and phone width, and the share sheet
  (`cargo run -p pile --example snapshot` with `PILE_SNAPSHOT_SHARE=1`).
