# Heptabase hands-on: how it looks and moves, held against pile

Looked at 2026-10-28, without an account. I opened public gallery whiteboards in headless Chromium
(`app.heptabase.com/p/whiteboard/<id>`, the read-only viewer that the gallery's **Open whiteboard** button opens),
read their DOM for measurements, browsed the marketing site, and read the keyboard-shortcuts and UI pages of the wiki.
`yt-dlp` isn't installed here, so I got the captions of tutorials 101–103 by playing each video in the headless browser and
saving YouTube's own caption response (kept in `/tmp`, not in the repo). Timestamps below are from those captions.

Companion slices: `model.md` (objects, keyboard table, structural verdicts such as "no canvas"), `vision.md`,
`reading-ai.md`, `business.md`. This file covers the look, the feel, and the flows. Where `model.md` already gives a
verdict, I point to it and don't repeat it.

Screenshots (`img/`, all from public pages):

| # | File | What it shows |
|---|---|---|
| 1 | `img/hands-1-board-overview-dark.png` | Alan's *Mindstorms* board fitted to the window (11 %), dark theme: sections, labels, arrows |
| 2 | `img/hands-2-cards-sections-arrows.png` | The same board at 31 %, light: cards, card colours, text colours, a section, arrows |
| 3 | `img/hands-3-card-open-side-panel.png` | A card opened from its header into the right panel, at reading size |
| 4 | `img/hands-4-zoomed-out-large-text.png` | 16 % with **Large text at small zoom** and **Show mention link** on |
| 5 | `img/hands-5-mindmap.png` | A mind map inside a section (*オブジェクト設計スタイルガイド*) |
| 6 | `img/hands-6-nested-whiteboards.png` | *How to Start a Startup*: 22 sub-whiteboards as tiles in two sections |
| 7 | `img/hands-7-timeline-board.png` | *American Political Ideas*: a horizontal timeline, eras as sections |
| 8 | `img/hands-8-journal-day-page.png` | Heptabase's own marketing image of a journal day (heptabase.com asset, not my capture) |

---

## 0. The short version

- **Heptabase's chrome is grey and its colour belongs to you.** The interface is near-black Inter on light grey
  (`#2e2e2e` on `#f7f7f7`, cards `#fff` on a `#eeeded` canvas). Headings are ink, not a hue. Every colour on a board is
  one the writer chose for a card, a section, an arrow or a run of text, and the tutorials show those colours carrying
  meanings the writer made up (which source a card came from, how far an article has got).
- **Structure without boxes.** Cards have no shadow and no visible border until selected. A section is a 40 % tint
  with a 2 px ring and a solid label pill sitting on its top edge. Arrows are thin ink lines with open chevrons.
  Mind-map nodes are plain text joined by coloured curves.
- **A card's title is a sentence, and the zoomed-out board is made of titles.** With **Large text at small zoom**
  on, cards shrink to their bold title at a readable size, so the zoomed-out board reads as a list of claims.
- **Opening is gradual:** select (blue ring), then hover to reveal the card's header, then open it beside the
  board at reading size (32 px title, 17 px text). The board stays where it was.
- **pile is already calmer in chrome** (no toolbar, no status bar, `PLAN-v0-core-flows.md:125-126`). Where it is
  louder than Heptabase: headings and links share the accent blue (`crates/pile/src/style.rs:235-240`, `:341`,
  `:345`), and floating cards have borders and shadows (`crates/pile/src/pad/thread.rs:1214-1218`).
- **Lessons worth taking** (§3): ink headings (open question); borderless, shadowless cards with a focus ring; a
  capped measure; first lines as the zoomed-out view of days; a week strip on day pages; an outline in shared pages;
  letting highlight colours mean what the writer says, and telling the agent.

---

## 1. What Heptabase does (facts)

### 1.1 Where I looked

| Source | What | Date |
|---|---|---|
| [heptabase.com/gallery](https://heptabase.com/gallery) | 24 boards on page 1 of 2, filterable by language and category (Books, Courses, Research …). 11 of the 24 are by "Alan" (Alan Chan, the CEO) | accessed 2026-10-28 |
| Viewer, e.g. [Mindstorms](https://app.heptabase.com/p/whiteboard/fab30d1b-c71b-402f-9dab-ee99ac48ef7c) | Read-only public board, no sign-in | accessed 2026-10-28 |
| [heptabase.com](https://heptabase.com/) | Marketing home | accessed 2026-10-28 |
| [app.heptabase.com](https://app.heptabase.com/) | Without an account: "Welcome to Heptabase", **Continue with Google** / **Continue with email**. Nothing else public | accessed 2026-10-28 |
| [Keyboard Shortcuts](https://wiki.heptabase.com/keyboard-shortcuts) | The interaction model | current wiki |
| [User Interface Logic](https://wiki.heptabase.com/user-interface-logic), [Fundamental Elements](https://wiki.heptabase.com/fundamental-elements) | Panels, toolbar, objects | current wiki |
| [Video Tutorials](https://wiki.heptabase.com/video-tutorials) | Says "we recommend starting with the first three videos"; marks 102 as "a bit outdated" | current wiki |
| [101: Sense-making with whiteboards](https://www.youtube.com/watch?v=HgvR2QkfwG0) | 27 min, published 2024-01-03 | captions read |
| [102: Nested whiteboards and tab groups](https://www.youtube.com/watch?v=zlGRxZHlDgM) | 28 min, published 2024-01-20 | captions read |
| [103: Tags and properties](https://www.youtube.com/watch?v=4kwIfzIJ0o0) | 12.5 min, published 2024-03-23 | captions read |

Boards I opened, with the object counts their DOM reports (`data-object-type`):

| Board (author) | Objects | Layout |
|---|---|---|
| [Reading Notes: Mindstorms](https://app.heptabase.com/p/whiteboard/fab30d1b-c71b-402f-9dab-ee99ac48ef7c) (Alan) | 33 cards, 7 sections, 29 connections, 1 text element | Sections as argument clusters, flowing top to bottom; arrows between clusters and within them; a source card ("Mindstorms: Highlights") off to the left (img 1, 2) |
| [American Political Ideas](https://app.heptabase.com/p/whiteboard/97c87e57-8502-489c-b9db-39c67e2c9f72) (Steven) | 15 cards, 63 PDF cards, 1 video card, 141 text elements, 16 images, 7 sections, 194 connections | A horizontal spine of dated text elements; eras as side-by-side sections; pink text-element labels and charts hang off the spine on curved arrows (img 7) |
| [Book Notes: The Mom Test](https://app.heptabase.com/p/whiteboard/4632b14c-c0ad-48b5-8e0e-e23cdff5824d) (Ian Hsiao) | 69 cards, 9 sections, 10 connections | Grey sections stacked in two columns, cards in rows inside them, almost no arrows |
| [How to Start a Startup](https://app.heptabase.com/p/whiteboard/82a19c72-5132-447c-b6f7-f167f6d4cda8) (Alan) | 1 card, 22 sub-whiteboards, 2 sections | "Organized By Topics" (green) beside "Organized By Lectures" (purple): the same material indexed two ways (img 6) |
| [オブジェクト設計スタイルガイド](https://app.heptabase.com/p/whiteboard/8cb66c24-07bf-47f9-a791-ff8934e8bc97) (Panda Program) | 34 cards, 42 mind-map nodes + 42 edges, PDF, highlight and image cards, 7 sections | Mind maps and photographed diagrams inside sections (img 5) |
| [《如何改變一個人》](https://app.heptabase.com/p/whiteboard/5e746388-0dd5-4be4-b2ab-acfee2185819) (Ian) | 53 cards, 35 highlight elements, 13 mind-map *card* nodes, 11 sections, 72 connections | A mind map whose nodes are cards |
| [心理學史](https://app.heptabase.com/p/whiteboard/dd0caeb9-f140-49f7-9460-8311dd72f2a2) (小實現 Derrick) | 187 cards, 24 sections, 162 connections | Course notes at scale |

### 1.2 The viewer's chrome

- **Top left:** a "Heptabase" logo button and the board's title. **Top right**, four icons: search ("Search this
  whiteboard", ⌘P), side panel, light/dark, table of contents. **Bottom right**, four controls: display settings,
  navigation mode, the zoom percentage, + and −. Nothing else on screen.
- **Display settings** has two switches: **Show mention link** ("Display visible link if an object mentions
  another") and **Large text at small zoom** ("Display larger text for card when zoom out"). Both start off.
- **Navigation mode** is a choice between **Mouse navigation** ("Right click to move / Scroll to zoom") and
  **Trackpad navigation** ("Slide to move / Pinch to zoom").
- A board opens fitted to the window: Mindstorms opened at 11 % in a 1440 × 900 window. The first time, it opened in
  the dark theme (img 1). I don't know why: headless Chromium normally reports light.
- The editing app (in the marketing screenshot `11-Reading-Knowledge-Screenshot` on heptabase.com) adds a breadcrumb
  ("Books / Mindstorms"), Share, a "…" menu, and chat, layers and calendar icons at the top. On the left a floating
  vertical pill holds the tools (select, connect, card, text, mind map, search, more). Section labels gain a "…"
  button.

### 1.3 Cards

Measured on Mindstorms (DOM, light theme):

- **Width 520 px**, the same for 32 of the 33 cards; height grows with content. A card shows **all of its text**
  at every zoom, scaled with the board (with Large text at small zoom off).
- **Shape:** 12 px radius (`rounded-xl`), **no box-shadow**. The 3 px border is drawn in the canvas colour
  (`border-whiteboard-background`, `#eeeded`), so it can't be seen until the card is selected, when it turns blue
  (`border-active`). The card is `#fff` on the `#eeeded` canvas: one step of lightness, no outline.
- **Header strip:** a 48 px row at the top of each card (`h-12`) holds the drag handle and, on hover, an open icon
  at the top left. Otherwise the card is all content.
- **Colour** is a fill from a fixed set: yellow, red, blue, green, orange, purple (`--bg-*-wb`, e.g. blue
  `hsl(197 47% 88%)`). On Alan's board, orange and blue cards mark special claims and examples (img 2).
- **Title:** the first block is an H1, 31.875 px (1.875 em) weight 600. Alan's titles are full sentences ("Children
  = the active builders of their own intellectual structures.") with key phrases in green text.
- **Body text:** coloured text and backgrounds from the editor palette: 9 text colours (gray, brown, orange, yellow,
  green, blue, purple, pink, red; e.g. green `#0f8f40`, yellow `#b5801a`) and 8 backgrounds. Alan uses green for
  his own key phrases and yellow-brown for the book's words (img 2, 3).

### 1.4 Typography

- **One face: Inter**, app and marketing site alike. Card text is 17 px on a 25.5 px line (1.5); H1 31.875 px / 600;
  text `#2e2e2e` (light) or `#e1e1e1` (dark).
- **Section labels:** 14 px bold `#2e2e2e` on the solid pill, truncated with "…" when longer than the section is
  wide (img 1: "Cultural issues of educatio…").
- **Mind-map nodes:** 16 px regular, no box.
- **Marketing site:** Inter with slightly tight tracking on headings (an 18 px heading measured −0.36 px), `#2e2e2e`
  on `#f7f7f7`.

### 1.5 Colour

From the viewer's stylesheet (`:root, [data-theme="light"]` and `[data-theme="dark"]`):

| Role | Light | Dark |
|---|---|---|
| Page (`--background-primary`) | `#f7f7f7` | `#212121` |
| Card (`--background-secondary`) | `#fff` | `#242629` |
| Canvas (`--whiteboard-background`) | `#eeeded` | `#191919` |
| Text | `#2e2e2e` | `#e1e1e1` |
| Selection | `rgba(75,155,230,.3)` | `rgba(35,131,226,.3)` |

Each of the six hues (yellow, red, blue, green, orange, purple) comes as a **family** used by every object:

| Use | Example (orange, light) | How it's made |
|---|---|---|
| Card fill | `hsl(31 64% 88%)` | A light tint |
| Section fill | the same at 40 % alpha | Tint over the canvas |
| Section ring | `hsl(33 79% 57%)`, 2 px inset | The saturated hue |
| Section label pill | `#e89a3b`, solid | The saturated hue |
| Connection | `--connection-orange: #e89b3d` | The saturated hue |

The dark theme isn't the light one dimmed: its fills are separate values at 17 % lightness and 50 % alpha, its pills
and rings are re-picked (e.g. green `hsl(147 100% 34%)`), and its text colours brighten (green `#0f8f40` becomes
`#1fdb85`, yellow `#b5801a` becomes `#ebc23b`). In img 1 the pills stay vivid on black while the fills nearly vanish.

### 1.6 Sections, arrows, mind maps

- **Section:** a tinted region (12 px radius, 2 px inset ring) with its title in the solid pill on the top-left edge,
  overlapping the region's top border (img 2). Cards sit inside with even gaps; nested sections occur (Mom Test:
  "Main ideas" holding a sub-flow). ⌘G wraps the selection in a section ([Shortcuts](https://wiki.heptabase.com/keyboard-shortcuts#tools-and-object-creation)).
- **Arrows (connections):** ink `#2e2e2e` by default, 4 px in board units (a hairline at 11–30 % zoom), curved
  (Béziers that fan out from one card to several, img 2) or elbowed. The arrowhead is an **open chevron** (path
  `M 1.5 0 L 8 6 L 1.5 12`), not a filled triangle. They can take the six hues; the timeline board uses ink only.
- **Mind map:** nodes are bare text (transparent background, an 8 px-radius hit area, no border). Edges are
  horizontal S-curves (`M x y C …`), 4 px, **coloured by branch**: blue for one subtree, green for another, orange
  for the trunk (img 5). A card can be a node: "right click to open the mindmap toggle. Once you do that, it becomes
  a center of a mindmap node" (101, 19:18).
- **Text elements:** free text on the canvas, not in the Card Library; the timeline uses 141 of them for dated
  events on its spine (img 7).
- **Sub-whiteboard tiles:** a grey tile with the board's name, "N Cards, M Whiteboards", and a grid of white chips,
  each showing the first words of one card on that board (img 6). You can see what's inside before going in.

### 1.7 Zoom

- **Large text at small zoom.** At 16 %, every card shows only its title, in large bold text, clipped with "…",
  on the card's colour (img 4). Sections keep their pills at full size. The zoomed-out board becomes a map of
  claims.
- **Show mention link.** Thin grey lines run from a card to every card it mentions. On Mindstorms, dozens fan out
  from "Mindstorms: Highlights" to the cards extracted from it (img 4, left). It's off by default.
- Zoom is ⌘-scroll around the pointer; `⇧1` fits the board, `⇧2` the selection
  ([Shortcuts](https://wiki.heptabase.com/keyboard-shortcuts#panning-zooming-and-quick-look)).

### 1.8 How a card opens

- **Click** selects it: the hidden border turns blue (3 px, 12 px radius).
- **Hover** shows an open icon at the card's top left. **Clicking it** opens the card in a right panel taking about
  a third of the window, at reading size: 31.875 px / 600 title, 17 px / 25.5 px text, bullets, links in blue, the
  author's green and yellow-brown text kept. A `»` at the top collapses it (img 3). The board stays put on the left.
- In the editing app ([Shortcuts](https://wiki.heptabase.com/keyboard-shortcuts#popups-new-tabs-and-the-current-whiteboard)):
  `⌘↩` on a selected card opens a **popup**, `⌘↩` again turns the popup into a **tab**, `⌥`-click puts it in the
  **side panel**, and tapping `Space` gives a **quick look**. 101 shows `⌘↩` expanding a new card to write in it
  (2:38). `model.md` §1.5 covers the three depths.

### 1.9 Outline and search on a board

- **Table of contents** (top-right icon): every section with a section icon, each expandable to its cards' titles,
  then the cards in no section, and an **Expand all** button. On a card page it lists headings instead
  ([UI Logic](https://wiki.heptabase.com/user-interface-logic#right-sidebar)).
- **Search** (⌘P) searches only this board; `↩` "locates the selected object" (it pans to it)
  ([Shortcuts](https://wiki.heptabase.com/keyboard-shortcuts#working-with-search-results)).

### 1.10 The journal's look (marketing images on heptabase.com)

Img 8 (`kb-daily-journals`) and `ai-research-journal`:

- A **week strip** across the top: `‹ Mon 1 · Tue 2 · Wed 3 · Thu 4 · [Fri 5] · Sat 6 · Sun 7 ›` plus a **Today**
  button. A dot before a day means it has an entry; the open day is a filled blue pill.
- **The date as the heading:** a small red uppercase weekday ("FRIDAY") over a large bold date ("Dec 5, 2025"),
  with a small outlined chip at the right ("1 todo", or "Done").
- An embedded, foldable grey block of the day's to-dos ("My Reading Plan"), each to-do with a blue "Today" due label.
- Then the writing: bullets with thin vertical guide lines per level and bold lead-ins. The second image uses
  toggles named Task / Capture / Thinking.
- At the bottom, an **Info** block: Created, Updated, Count (words and characters), Whiteboards (1), Tags (0) "Add
  tag…", with a **Hide** button.
- Chat beside it shows its work as collapsible rows: "Thought completed", "Viewed Sep 27, 2025 → Nov 27, 2025",
  "Searched in Journal 'linear algebra concepts and notes'", then the answer with numbered citations `[1]`.

### 1.11 The marketing site and gallery

- **Hero:** "Master anything you learn. Do your best research with AI." Under it: "Heptabase is an intelligent,
  visual knowledge base built for students, researchers, and lifelong learners." One black pill button, **Start
  your 7-day trial**, and a Home / AI Tutor switch above.
- **The product on a painted backdrop:** the hero video and every feature screenshot sit on a soft pastel sky or
  meadow, so the grey app stands out without a device frame.
- Then: "Use whiteboards and cards to clarify your thinking and stay in flow"; a feature list (Block-Based Editor,
  Bi-Directional Links, Readwise, PDF Annotation, Daily Journals, Web Clipper, Zotero, "Heptabase CLI works with
  Claude Code, Codex, etc."); "All the essentials, done right" ("Blazing fast: Search over 10,000 notes in less than
  a second", Offline access, Real-time collaboration, Mobile ready); a wall of tweets; and "Explore what people are
  making", three gallery boards.
- **Gallery cards:** a thumbnail of the whole board on the grey canvas, a bold title, a one-line grey description
  that truncates, the author's avatar and name. A board's page has the title, description, **Open whiteboard**,
  Language, Category, "About this creator", and "Share your whiteboards with the world … Submit my whiteboard".

### 1.12 The interaction model, for feel

The full table is in `model.md` §1.6. What matters for how it feels:

- **Creation is one gesture on empty canvas:** double-click makes a card, ⌘-double-click a text element; single
  letters pick tools (`V C N T M G W`).
- **An Esc ladder:** `↩` edits the selected object, `Esc` goes back to selecting it, `Esc` again deselects. In a
  card, `Esc` selects the current block and arrows move between blocks.
- **`⌘↩` means "one step further"** wherever you are: check a to-do, fold a toggle, open a popup, make the popup a
  tab, send a chat ("The same shortcut can do different things depending on focus").
- **Typing is converted as you go:** `->` `=>` `<=>` `>=` `<=` `--` `...` become `→ ⇒ ⇔ ≥ ≤ — …`, and
  "Immediately after an automatic formatting conversion, press `Backspace` to undo that conversion".
- **Journal keys:** `⌘⇧D` today, `⌘⌥[` / `⌘⌥]` previous and next day, `⌘⇧J` shows or hides the day's to-do area.

### 1.13 The flows in tutorials 101–103

**101, sense-making with whiteboards** (Alan, 2024-01-03):

1. "think about a topic that you care about and then create a whiteboard" (1:45).
2. Double-click the canvas for a card and give it a title; `⌘↩` expands it (2:21–2:38). Markdown as you type
   (bullets, Tab, `[]`, `#`), or `/` for code, inline math, tables (2:46–3:51). `@` mentions a card; `↩` opens it,
   `⌥`-click opens it in the right sidebar (4:06–4:21).
3. Backspace removes a card from the board but it stays in the Card Library and can be dragged back; deleting it is
   a separate right-click command (4:46–5:05). A text element (⌘-double-click) is gone when deleted (6:27–6:54).
4. **Extracting a book.** Open the long "Mindstorms Highlights" card in the right sidebar and expand its toggles
   (8:22–8:29). Copy a sentence, paste it on the board as a new card, make it the title (8:46–9:19). Drag paragraphs
   out into new cards, or onto existing ones (10:00, 10:42). Draw arrows (10:56), colour the important ones (11:02),
   select and `⌘G` for a section and colour it (11:06–11:21). The whole book took "three, four hours" (11:51).
5. **PDFs:** drag them onto the board, open one in the right sidebar, highlight text or draw an area highlight
   round a figure, drag the highlights onto the board. A highlight's locate button opens the page at the passage
   (12:59–15:04).
6. **Synthesis.** On a new topic board, visit three old boards and shift-click the cards already marked yellow;
   `⌘C`, `⌘V` with "sync pasted cards", so each is "the same card" now on "five different whiteboards"
   (16:42–17:18). Recolour by source, blue for Alan Kay and green for Bret Victor, so "we can distinguish all these
   cards from three different sources" (17:43–18:41). Tidy them into a grid (18:28). Right-click a central card →
   mind map, and arrange the rest as branches (19:12–22:30). Branch "product idea" nodes off it, Tab a child "Design
   spec of the MVP", turn that node into a card and write the spec (22:52–23:54).

**102, nested whiteboards and tabs** (2024-01-20; the wiki now calls it "a bit outdated"):

1. Right-click → a whiteboard inside the whiteboard; a breadcrumb shows the depth. "I usually don't recommend
   creating more than three or four layers" (1:53–2:35).
2. Top-level boards sit on **the Map**, arranged by area: "It's like an entry of your memory palace" (3:05–3:27,
   4:40–5:50). Alan has "almost 5,000 cards and 100 whiteboards" since 2021 (3:49).
3. **Colour as a status:** for wiki articles, red when titled, orange as a draft, yellow to translate, blue to add
   screenshots, green when published (18:10–18:44).
4. A *Startup Diary* board: years side by side, coloured cards for important events (20:45–21:03). One card shows
   "Appear in 4 whiteboard", which lists where else it is (22:00).
5. "you don't really need to figure out your organization from the very beginning … Once a whiteboard grow big,
   that's the best time you think about creating the sub-whiteboard" (24:20–24:43); for him that was at 200–400 cards
   (24:02).
6. Tabs: a search result opens as a popup, `⌘↩` makes it a tab; pin tabs, put pins in folders, keep one tab group
   per context: Product, Growth, Company, Life (25:43–28:08).

**103, tags and properties** (2024-03-23):

1. "you don't need to use tag unless you find it useful" (0:42).
2. Select every card on a *Semiconductor Supply Chain* board and tag them `company`; the tag opens as a table
   (3:09–3:25). Add number properties (stock price, revenue), a checkbox (invested), a relation to the `CEO` tag (a
   backlink appears on the other card), an `Insight` text property reused from other tags, wrapped cells, a sort, a
   select (research status), a kanban view grouped by it, and a filter for "not empty" (3:25–8:59).
3. The rule: "Whiteboard is particularly good at breaking down complex knowledge into atomic pieces … tag is
   particularly good at comparing notes that has the same type … You usually don't use tag to organize a topic"
   (9:32–10:35). His tags are types: meeting notes, investor updates, feature requests, interviewees, drafts, tasks
   (10:42–11:45).

---

## 2. Why (their stated reasons)

| Idea | What they say | The problem it answers |
|---|---|---|
| Cards live in a library, boards only place them | "we believe that knowledge should be reusable across topics" (101, 5:08); "the same concept or knowledge can appear under different topics" ([Fundamental Elements](https://wiki.heptabase.com/fundamental-elements)) | A note written for one topic is lost to the next |
| Breaking sources into titled cards | "The essence of learning is you have consumed all this information, but then you restructure it in your own way" (101, 11:31–11:45); "When your note lives in the format like this, you can't see any structure" (101, 7:54) | Long notes hide their structure |
| Space as memory | "you can leverage your visual memory to immediately remember how you think even after a long time" (102, 23:31); boards, unlike folders of "a hundred different files", show what a topic is about (102, 23:05–23:28) | Finding and recalling old thinking |
| Colour for source and status | "so I can distinguish that these cards are from different sources" (101, 17:43); the wiki-article colours (102, 18:10) | Seeing provenance and progress at a glance |
| Organise late | "you don't really need to figure out your organization from the very beginning" (102, 24:20) | Filing decisions up front slow you down |
| Tags for types | "you don't use tag for researching a topic. You use tag to organize notes that have the same type" (103, 11:49) | Tags turning into a second, worse topic tree |
| Browser-like UI | Heptabase "serves as the 'browser'" for your "knowledge network" ([UI Logic](https://wiki.heptabase.com/user-interface-logic), meta description) | Moving between many notes without a folder tree |

`[INFERENCE]` The visual choices (grey chrome, invisible borders, sentence titles, large text when zoomed out) aren't
explained anywhere I read. They follow from the reasons above: once a board's meaning is carried by the writer's
colours and positions, the app has to keep its own hues and lines out of the way, and when the board is small, the
title is the part that has to stay readable.

---

## 3. Lessons for pile

### 3.0 pile's look today, beside Heptabase's

From `crates/pile/src/style.rs`, the plans, and existing snapshots: `target/feedback-snapshots/bullets-mac-light-after.png`,
`docs/research/onboarding/sidebar.png` and `ask-card-and-setup.png`, `target/settings-snapshots/mac-agent-light.png`,
and `target/snapshots/focus-dark.png`, a pile-editor fixture drawn in a proportional sans. I didn't render anything new.

| | Heptabase | pile |
|---|---|---|
| Page / ink (light) | `#f7f7f7` / `#2e2e2e`, cards `#fff` | Warm paper `#FBFAF7` / ink `#1F1D1A` (`style.rs:168-169`) |
| Page / ink (dark) | `#191919` canvas, `#242629` cards / `#e1e1e1` | `#1B1A18` / `#E8E5DF` (`style.rs:179-180`) |
| Face | Inter, 17 px, line 1.5 | One monospaced family, Iosevka else Menlo (`PLAN-roadmap.md:74`), line 1.65 (`style.rs:196`) |
| Headings | Ink, weight 600, sized | Bold **in the accent blue** (`style.rs:235-240`, `:341`), sized in page mode |
| Links | Blue | The same accent (`style.rs:264`, `:345`) |
| Measure | Cards 520 px; reading panel about a third of the window | "a column that widens with the window" (`PLAN-roadmap.md:74`) |
| Chrome | 4 icons top right, 4 controls bottom right (viewer); breadcrumb, toolbar and panels (app) | A 40 px title bar with the day in the small muted size; "There's no toolbar or status bar; chrome appears only when asked for" (`PLAN-v0-core-flows.md:119-126`) |
| Floating cards | No shadow, invisible border, blue ring when selected, 12 px radius | Thread card: paper fill, 1 px faint border, 6 px radius, `shadow_md` (`pad/thread.rs:1214-1218`); same for the `[[` menu (`pad/link_menu.rs:459-463`) and right-click menu (`pad/context.rs:300-304`) |
| User colour | 6 object hues + 9 text colours + 8 text backgrounds, each tuned per theme | 9 highlight colours (`crates/pile-markdown/src/colour.rs:20`), 5 in the menu (`PLAN-v0-core-flows.md:416`), tinted at 65 % / 30 % alpha (`style.rs:308-311`) |
| App's own hue | Blue for selection only | Amber reserved for threads, "far in hue from the selection's blue" (`PLAN-threads.md:119-121`) |
| List structure | Bullets with vertical guides per level | Drawn bullets (disc, ring, square, `PLAN-editor.md:682-686`); indent guides that end with the list (`PLAN-roadmap.md:74`) |

### 3.1 Colour belongs to the writer

**L1. Headings in ink. Adapt (open question 1).** Heptabase colours no headings. In pile, blue means heading, link
and caret at once (`style.rs:238`, `:341`, `:345`; the caret is the accent, `style.rs:369`). Size and weight already
make a heading in page mode. Making `heading` `p.ink` in `markdown_editor` (and the source-mode `Role::Heading`)
leaves blue meaning "you can follow this", and leaves amber meaning "a thread is here".

**L2. Colour families tuned per theme. Already have, mostly.** pile's highlights are tinted by alpha over the paper
(`style.rs:308-311`), which is how Heptabase makes its dark fills (0x66 alpha). Where Heptabase re-picks values for
dark mode is text colour, which pile doesn't have. **Avoid coloured text:** it would need
`<span style="color:…">`, and pile writes only syntax other tools read (`PLAN-editor.md:819-823`). Highlights already
do the job Alan's green and yellow-brown text does.

**L3. Colours mean what the writer says. Adapt.** Alan's colours mean "from Bret Victor" on one board and "draft" on
another (101, 17:43; 102, 18:10); the app never assigns a meaning. pile is already like that (five highlight
colours, no meanings). The step Heptabase can't take: highlights are planned as a fact the agent reads
(`PLAN-roadmap.md:34`). `[INFERENCE]` If a page or `agent/SOUL.md` says what the colours mean ("green = done, red =
needs a source"), the agent can answer "what's still red this week?" from the files. That's a line in the `pile`
skill and the welcome page; nothing to build.

### 3.2 Structure without boxes

**L4. Floating cards without border or shadow. Adopt (open question 3).** Heptabase separates a card from the canvas
with one step of lightness (`#fff` on `#eeeded`), no outline and no shadow, and draws the blue ring only on
selection. pile's thread card, `[[` menu and right-click menu each have a border **and** a `shadow_md`
(`pad/thread.rs:1214-1218`, `pad/link_menu.rs:459-463`, `pad/context.rs:300-304`). For the **thread card**, which
sits in the text like a paragraph: give it a fill a step off the paper (the settings page's `p.faint.opacity(0.07)`,
`settings_page.rs:3654`), drop the shadow, radius about 10 px, and draw an accent ring only while it has the caret.
Menus can keep their shadow: they float over text and are gone a moment later.

**L5. Lines and hierarchy. Already have.** Heptabase's arrows are hairlines with open chevrons; its mind-map branches
are curves with no node boxes; its bullets have thin guides. pile's lists already show hierarchy the same way:
indent guides, drawn bullets, nothing boxed (`PLAN-editor.md:682-686`). **Avoid per-branch colours** (img 5): on a
board the colours tell subtrees apart, but in running text they'd be noise. `model.md` §3.2 already says no to mind
maps and drawn arrows.

**L6. Mention lines. Avoid.** Heptabase ships them off, and with them on, img 4 is mostly grey threads. In pile the
link in the text is the line.

### 3.3 Reading size and the zoomed-out view

**L7. A capped measure. Open question 2.** Every place Heptabase sets text for reading keeps lines short: 520 px
cards (about 60 characters of 17 px Inter `[INFERENCE]`) and a side panel about a third of the window. pile's column
widens with the window (`PLAN-roadmap.md:74`). A maximum column of about 72 characters, centred, with the widening
only below that, would give the same calm on a wide window. Tables could still take the full width (pile-editor
already lays tables out separately, `PLAN-editor.md:617-628`).

**L8. Titles are the zoomed-out view. Adapt, for days.** Large text at small zoom works because a card's first line
is a claim (img 4). pile already treats "the first line is the title wherever one is needed"
(`PLAN-v0-core-flows.md:65`) and the picker labels days "Thu 8 Oct 2026 · first line…" (`:346`). **Do the same in
the sidebar's Files tab under `days/`**: each day as "Thu 8 · its first line", muted after the date. That makes the
sidebar the zoomed-out journal, at the cost of reading each day's first line (the picker already does,
`PLAN-roadmap.md:157`). Also `[INFERENCE]`: a sentence of advice in the welcome page, "start a stem with a sentence
that says what it is", for the same reason Alan titles his cards with sentences.

**L9. Outline when there are no headings. Adapt.** Heptabase's board TOC goes sections → cards, and expands. pile's
Outline tab lists headings (`PLAN-v0-core-flows.md:91`). Day pages are mostly bullets (the feedback snapshots and
`research/notes-corpus.md` are the evidence to check) `[INFERENCE]`, so on a page without headings the Outline tab
could list the top-level items' first lines, `↩` jumping to each, just as it does for headings.

### 3.4 Opening without losing your place

**L10. Open at reading size, beside or under, never replacing. Already have the parts; see `model.md` §3.3 (peek).**
What the viewer adds on top of `model.md`'s verdict: the opened card is set at the page's own reading size and type,
with the whole card visible. pile's thread card already uses the same embedded editor as the page
(`PLAN-threads.md:145`); the peek card `model.md` proposes should too, with no smaller "preview" type.

**L11. Hover reveals, click selects. Note.** Heptabase hides each card's open control until hover and shows the ring
only on selection, so a still board has no controls on it. pile's equivalent is that thread marks are a fill and a
dot, with nothing else until ⌘L (`PLAN-threads.md:119-122`). Keep that rule for anything added (peek, connections):
nothing on the page until the caret or pointer asks.

### 3.5 The day page

**L12. A week strip for day pages. Adapt (open question 4).** Heptabase's journal header is a week, with dots on
days that have writing (img 8). pile's title bar shows one day, small and muted, centred
(`PLAN-v0-core-flows.md:121`), and ⌥⌘[ ⌥⌘] step blind. The strip fits pile's chrome rule if it appears only
**while you step or while the pointer is over the date**: the seven days of the week in the title bar, a dot where
`days/YYYY-MM-DD.md` exists (a file check per day), the open day in the accent; click a day to go there. On the
iPhone, the same row in the panel's header. `model.md` §3.2 proposes a Week view; this is its entrance.

**L13. The Info footer. Already have, finer-grained.** Heptabase puts created / updated / word count / where-used in
a block under the journal (img 8 notes). pile shows when and by whom each line last changed when the page is still
(`PLAN-v0-core-flows.md:317-322`) and plans a folded one-line frontmatter ("Thu 8 Oct · edited 14:32", `:67`). Don't
add a footer. "Where it's used" is S4's connections (`model.md` §3.2).

**L14. The date as the heading. Note.** Heptabase draws the weekday small and red over a large date. pile's day pages
start with their first line, the date living in the title bar. `[INFERENCE]` Keep it that way: a drawn date heading
would be text that isn't in the file, and pile's rule is that how a document looks is decided by its bytes
(`PLAN-editor.md:79`).

### 3.6 Interaction

**L15. `⌘↩` as "one step further". Already have.** pile's `⌘↩` sends a thread and, in the picker, opens in a new
window (`PLAN-v0-core-flows.md:366`); both go one step further. Keep the meaning when new surfaces get `⌘↩`.

**L16. Typing conversions (`->` → `→`). Avoid by default.** They change bytes you typed, which surprises Vim users
and breaks code in prose. If it's ever offered, use Heptabase's escape: Backspace right after undoes the conversion.

**L17. Quick look on `Space`. Avoid the key.** `Space` is pile's Vim leader (`Space Space`, `Space /`,
`PLAN-roadmap.md:77`). `model.md` gives peek `⌥`-click / `K` / `⌥↩`.

### 3.7 Sharing and showing

**L18. Shared pages read like the viewer. Adopt.** A public board opens with no account, offers a light/dark switch,
an outline and search, and shows the author's name. pile's share is planned as "one static HTML page (CSS inline, no
JavaScript, dark mode …)" (`PLAN-roadmap.md:171-173`). Add: a heading outline at the top as plain anchor links (no
JavaScript needed); the reading measure of L7; the page's title and date at the top. Light and dark can follow the
reader's system through `prefers-color-scheme`, so no switch is needed without JavaScript.

**L19. A gallery of real work as the proof. Adapt, later.** Heptabase's site shows real boards; 11 of the 24 on the
gallery's first page are the CEO's own. For pile, the equivalent is real day pages and threads, which are private by
nature. **Private Mode** (`PLAN-v0-core-flows.md:418`), which keeps the shape of every word but not the word, makes
screenshots of real pages safe for a site. Heptabase's other presentation habit is also cheap to copy: the product UI
on a soft painted backdrop, with one call to action.

**L20. Tutorials: the founder, real data, one idea per video, chapters. Adopt** for pile's first video. 101 is 27
minutes on one idea (sense-making on a board), using Alan's own boards, with chapters in the description, and it
opens with why the tool exists (0:27–1:19). pile's version is one idea too: write in today's page, stem a note, ask a
thread, on Sahil's own journal shown in Private Mode.

### 3.8 Flows (structural verdicts are in `model.md`)

- 101's extraction (copy a sentence → new card → make it the title → drag paragraphs in) is pile's S3, stemming a
  selection, which `model.md` §3.2 says to take off hold. Seen as a flow: the source stays open beside the board while
  you extract. In pile that's the peek card (L10) holding the source while you stem from it.
- 101's synthesis needs the same note in several places ("sync pasted cards"). In pile that's a link in several
  pages, already the model (`model.md` §3.1).
- 103's tags-as-types: `model.md` §3.2 (frontmatter `type:` and a table view later).

---

## 4. Open questions for Sahil

1. **Headings in ink instead of the accent blue (L1)?** Blue would then mean only "you can follow this" (links, and
   the caret).
2. **A maximum measure for the page (L7)?** About 72 characters, centred, tables excepted; or keep the column
   widening with the window.
3. **The thread card without border or shadow (L4)?** A fill a step off the paper, an accent ring only while it has
   the caret.
4. **A week strip on day pages (L12)?** Shown while stepping days or hovering the date, with dots on days that have
   a file.
5. **Days with their first lines in the Files tab (L8)?** "Thu 8 · first line…", the way the picker labels them.
