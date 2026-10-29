# Heptabase, and what pile takes from it

Read 2026-10-28, for Sahil ("a bunch of their ideas and approach are very much learnable from; let's get everything we
can"). Five slices, each with sources, reasoning, lessons marked Adopt / Adapt / Avoid / Already have, and questions:

| Slice | What it covers |
|---|---|
| [vision.md](vision.md) | The six vision essays, 1.0, interviews: their theory of knowledge work, build order, positioning |
| [model.md](model.md) | Objects (cards, whiteboards, journal, tags, tabs), the journal → card → whiteboard → writing path, screen, keys, sharing, onboarding |
| [reading-ai.md](reading-ai.md) | Reading method, highlights, sources in (clipper, PDFs, video), every AI feature, what the AI may read and change, pricing |
| [business.md](business.md) | Dated timeline (≈600 roadmap rows), pricing history, funding and team, data/sync stance, import/export, roadmap communication, community, support, complaints |
| [method.md](method.md) | Storyboards (25 frames, HTML mockups in pile's style) for stem a selection, answer → stem, connections, peek and the method end to end |
| [look.md](look.md) | Real renders of pile with each Look variant (17–21) beside today's |
| [hands-on.md](hands-on.md) | Public gallery boards in the viewer, tutorials 101–103 step by step, the visual language; screenshots in `img/` |

## The picture in five lines

1. **Their idea is context, not canvas.** "An idea loses most of its meaning if I can't remember the context behind
   it." The whiteboard is how they keep context; pile's day page keeps it by time, without anyone arranging anything
   (vision §0, L1). Same problem, different layer.
2. **Their method ends in a list of links.** Break a source into one-idea notes titled by a sentence; the source becomes
   links to them; writing starts as pasted links you rewrite in your own words (model §1.3, reading §1.1). A pile note of
   headings with links under them already *is* their end state. The missing pieces are gestures, not a canvas.
3. **They built one stage first and said no a lot.** Whiteboards first, the journal 13 months later as a fix ("users
   don't want to create cards for fleeting ideas"), sharing last; "what not to build" as the main discipline (vision §1.6).
4. **They gave up what pile is built on.** "A pure local tool" in v1; by 2025 sync can't be turned off ("prone to data
   errors"), local auto-backups are gone, restoring a backup goes through support, no end-to-end encryption; sync rewritten
   twice and "improve sync stability" every year (business §0.4–5). Their users' standing complaints are price, privacy,
   lossy export, slowness on big boards and the iPad, roadmap items that never ship, and AI ahead of the basics.
5. **Their AI is everywhere and reads everything.** Many entry points (one added in 2024, removed in 2025), an agent that
   files and restructures your boards, a server-side index of your notes, no zero-retention promise, credits from $11.99
   to $71.99 a month (reading-ai §1.5–1.11). Its best parts are answers that cite the exact passage and skills you write
   by talking.

The rest of this page is the merged, ranked list. Where slices overlapped (three of them independently arrived at
"stem a selection"), it's one item here.

## What to do, ranked

### Next product tranche: the writing method, in pile's terms

These four turn Heptabase's whole journal → card → writing path into pile gestures, on files, with no canvas.

| # | Item | Heptabase origin | pile change |
|---|---|---|---|
| 1 | **Stem a selection** (S3, on hold): select lines in a day, one key makes them a note and leaves a link; or appends them to an existing note | "Turn into new card", dragging journal text onto a board, dissecting a source (vision L3, model §3.2, reading L1) | `PLAN-stems.md:95-107`, already specified |
| 2 | **Answer → stem**: a thread's answer becomes a note the same way | Drag an AI answer onto the whiteboard (reading L11) | Same gesture as 1, on the thread note |
| 3 | **Connections that say where** (S4): each page that links here, at its line, under its heading, opening at that line | Every card lists "which whiteboards, and where" (model §3.2) | `PLAN-stems.md:109-118`; a Connections tab in the sidebar |
| 4 | **Peek**: a linked note shown in a card under the line (⌥-click, ⌥↩ in the picker, Vim `K`), and **⌘⇧↩ in the picker inserts a link** | Side panel for reading cards while writing; writing from pasted links (model §3.3–3.4) | Reuses the thread card and image preview mechanism |

With these, the method is: write in the day → stem what matters → a note collects links → write from it with peeks open.
Pile should write that down as a short method page in Sahil's voice (vision L16: "ship a method, not just a tool").

### Keep, and say out loud (pile's differentiators, which Heptabase's history proves)

| # | Item | Why now |
|---|---|---|
| 5 | **A tested guarantee**: your files are the truth; sync can be turned off and on without loss; recovery needs no one (`PLAN-guarantees.md`) | Heptabase withdrew exactly this (business D1). Note: business.md also proposes "local snapshots are never removed"; that conflicts with retiring folder snapshots once the bucket backs up everything, so the guarantee should be about the files and the bucket, not snapshots |
| 6 | **End-to-end encryption and the recovery kit, self-service** | Their most-cited privacy complaint; E2EE "for chosen cards" has sat at Priority 2 for years |
| 7 | **One way into the agent, opt-in, nothing on the day page** | Their AI-everywhere phase is a named complaint (2026-08 community letter) |
| 8 | **What the agent can read, said candidly, and exclusions enforced** (an ignore file and/or a frontmatter flag) | They say their switch "doesn't restrict what it can read"; candour without enforcement (reading L17) |
| 9 | **No credits; show what each thread costs and which model and privacy terms it used** | Credits are their most confusing pricing (reading L21) |
| 10 | **Answers cite the exact passage**, landing on the text the way thread anchors already do | Their best AI feature (reading L3; `PLAN-threads.md:43-47`) |

### Communication and business (cheap, start before outside users)

| # | Item | Notes |
|---|---|---|
| 11 | **Public dated roadmap and changelog**, with an honest "Not now" list and ≤5 Next items with the date they entered | Their Shipped table (date, version, clip) is the model; their stale "Priority 1" is the warning (business R1–R3). `CHANGELOG.md` required by `scripts/release.sh` |
| 12 | **"What pile doesn't do"** in the roadmap's principles: no canvas, no organising agent, no tabs, no credits, no inline topic tags | Their main discipline (vision L15) |
| 13 | **A founding price for hosted sync, kept forever; a written promise of what happens to your bucket when you stop paying** | Early-bird prices kept since 2022 earned them loyalty (business P2) |
| 14 | **A gallery of skills and day-page setups**, not boards | What pile users make (business C1) |
| 15 | **Founder-led first sessions; a first video that's you, real notes, one idea, chapters** | How they onboarded; 101 is the model (model §1.8, hands-on L20; `research/onboarding.md`) |
| 16 | **Do the platforms you have well before adding the next** | Electron gave them three desktops in nine days and cost them iPad and big-board performance; Android launched as a lagging copy (business L1–L2) |

### Look (taste calls; I'd render each before deciding)

| # | Item | Heptabase origin |
|---|---|---|
| 17 | Headings in ink instead of blue (blue is heading, link and caret today) | They colour no headings; colour belongs to the writer (hands-on L1) |
| 18 | Cap the page column at ~72 characters | Every reading surface keeps short lines (hands-on L7) |
| 19 | Thread card without border or shadow: a fill one step off the paper, a ring only while focused | Cards float without chrome (hands-on L4) |
| 20 | Week strip on day pages, shown while stepping days or hovering the date | Journal header (hands-on L12) |
| 21 | Files tab shows each day as "Thu 8 · its first line"; outline falls back to top-level bullets | Titles as the zoomed-out view (hands-on L8–L9) |
| 22 | Highlight colours mean what you say they mean, so the agent can answer "what's still red?" | Writers assign meanings per board (hands-on L3) |

### Later, when its prerequisite exists

- **Web clips as Markdown in `reading/`**, with the frontmatter Sahil's Obsidian clippings already use; the clipper fetches,
  the agent's network stays off (reading L5). Fits the Worker inbox idea.
- **Readwise and Kindle one way in**, never two-way (they shipped a fix for lost edits on 2026-10-27; reading L6).
- **Skills written by talking, run with `/`**, two reading skills built in (reading L12).
- **A Week view**: several day pages in one scroll, and a thread over that range (model §3.2, reading L15).
- **Types, not topics**: frontmatter `type:` plus a table view (model §3.2).
- **Pinned pages** in the sidebar instead of tabs.
- **Shares**: a note shares with its stems; day pages never by default; a headings outline as anchors (model §3.5, hands-on L18).
- **Transcripts** of video and podcasts as Markdown with timestamp links; **PDF → Markdown** as a skill, no PDF reader.

### Avoid

A canvas as the spine (if ever, read JSON Canvas from imported vaults, read-only); an agent that files and restructures
your notes (proposals as diffs instead); tabs; inline topic tags; mention lines between notes; typing conversions that
change your bytes (`->` → `→`); `Space` as quick look (it's the Vim leader); a server-side index of notes; credits;
AI that extracts the ideas for you while you're learning ("outsourcing is meaningless" there, by their own founder);
launching a platform that lags the others.

## Already pile's, confirmed by the comparison

Local files as the store; nothing in files but `id` and `created`; context kept without arranging; personal first with
static shares; quiet chrome; a colour reserved for threads; line ages; per-line authorship (finer than their "created by
AI" flag); feedback kept in your own file (`agent/feedback.md`) rather than thumbs sent to a vendor; views and skills as
files, where their "Meta Apps" API is still years away.

## Decisions for Sahil

1. **Order:** the writing-method tranche (1–4) after images and files sync, or before? I'd put it right after the QR code
   and asset sync: those protect what exists; this is the next thing that makes pile better than what you had.
2. **Canvas, ever?** I'd say no, and write it on the "doesn't do" list; read imported `.canvas` files read-only.
3. **Look (17–22):** say which to render; I'd start with headings in ink and the capped column.
4. **Public roadmap and changelog now** (small, from the roadmap's status table), or at the first outside user?
5. **Agent learning boundary:** the agent explains and quizzes, but doesn't do the breaking-down for you. Keep that as a
   rule for built-in skills?
6. **Exclusions from the agent:** an ignore file, a frontmatter flag, or both?
7. **Founding price and the lapse promise** for hosted sync, when it exists.

The slices hold more questions (whether peek is editable, sentence-titled stems as a habit, a tutor at all, where clips
live, community venue, support promise); they matter once the items above are chosen.
