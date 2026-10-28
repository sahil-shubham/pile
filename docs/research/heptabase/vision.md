# Heptabase's vision, and what pile should take from it

Research for pile, 2026-10-28. Slice: Heptabase's vision essays and the founder's public writing on why the product
is shaped the way it is. Other slices cover the data model, the hands-on workflows, AI, pricing. No code changes.

Sources read in full (all by Alan Chan, co-founder and CEO, unless noted):

| Date | Source |
|---|---|
| 2020-06-29 | [01 The Context](https://wiki.heptabase.com/the-context) (written in college, "two years before he started building the early-alpha Heptabase") |
| 2020-07-16 | [02 A New City](https://wiki.heptabase.com/a-new-city) |
| 2021-04-26 | [03 A Forgotten History](https://wiki.heptabase.com/a-forgotten-history) (Engelbart, Nelson, Kay; "one month before he started building the early-alpha") |
| 2021-10-29 | [04 The Knowledge Lifecycle](https://wiki.heptabase.com/the-knowledge-lifecycle) (the wiki index dates it 2021/10/28; "one month after the company was incorporated") |
| 2022-06-24 | [How to do research with modern note-taking tools?](https://alanchan1209.medium.com/how-to-do-research-with-modern-note-taking-tools-4be8e0414653) (Medium) |
| 2023-01-01 | [To Heptabase Users: 2022 Recap](https://medium.com/heptabase/to-heptabase-users-2022-recap-82b1e188ef8c) (Medium blocks direct fetches; read via the [Wayback copy](http://web.archive.org/web/20251018211445/https://medium.com/heptabase/to-heptabase-users-2022-recap-82b1e188ef8c)) |
| 2023-05-01 | [05 The Roadmap](https://wiki.heptabase.com/the-roadmap) |
| 2023-08-12 | [Heptabase vs Notion vs Obsidian](https://alanchan1209.medium.com/heptabase-vs-notion-vs-obsidian-3d1740c7745) (Medium) |
| 2023-08-31 | [Heptabase 1.0](https://wiki.heptabase.com/version-one) |
| 2023-10 | [Reddit AMA](https://www.reddit.com/r/IAmA/comments/17colc2/i_am_alan_chan_cofounder_of_heptabase_a_visual/) |
| 2023-12-07 | [Ness Labs interview](https://nesslabs.com/heptabase-featured-tool) |
| 2022-01 → now | [YC company page](https://www.ycombinator.com/companies/heptabase) (W22; the page now reads differently from the 2022 tagline, see §1.7) |
| 2024-08, 2024-11 | AMAs: [August 2024](https://wiki.heptabase.com/ama-2024-08), [November 2024](https://wiki.heptabase.com/ama-2024-11) |
| 2025-09-26 | [The Best Way to Use AI for Learning](https://medium.com/heptabase/the-best-way-to-use-ai-for-learning-762c3467bdf1) (Medium) |
| — | The method pages the essays point to: [Learn & research a topic](https://wiki.heptabase.com/the-best-way-to-acquire-knowledge-from-readings), [Capture ideas & knowledge](https://wiki.heptabase.com/three-ways-to-make-sense-of-your-fleeting-thoughts-in-journal); the [homepage](https://heptabase.com/) as of today |

Not read: the two YouTube videos listed under "Public Info" that compare tools
([Note-Taking Evolved…](https://www.youtube.com/watch?v=66Bn4xrshog),
[Unveiling Heptabase's Bright Future](https://www.youtube.com/watch?v=IW4dROklMzE)) are Tom Solid's ICOR channel,
with affiliate links in the description, not Heptabase's; `yt-dlp` isn't installed here, and the interview's companion
blog post is a 404. The Chinese-language podcasts (星箭廣播 127, 128, 156) were not transcribed.

---

## 0. The short version

1. **Their theory.** Knowledge work is a lifecycle, *explore → collect → think → create → share*, and the damage is
   done between the stages: switching tools scatters an idea's context, and "an idea loses most of its meaning if I
   can't remember the context behind it" (04). Understanding comes from **atomising** sources into one-concept cards
   titled by a sentence, then **arranging** them; the whiteboard exists to keep each card's *thinking context*, not
   to draw. Graphs and folders are rejected as answers to *storage*, not *understanding*.
2. **Their order.** Pick the one stage you can be best at, win people there, then join the stages (02, "a new city").
   They built **think** first (2021–22: whiteboards), then **collect** (2022–23: Journal, PDFs, mobile, web), then
   **create** (2023: editor, tags, exports), and only then **share/explore** (2024 onwards: collaboration). The
   Journal, the feature nearest pile's day page, arrived thirteen months in, as a fix: "users don't want to create
   cards for fleeting ideas" (2022 Recap).
3. **Their positioning.** Not a note-taking app but "a dedicated learning tool"; one opinionated workflow, out of the
   box, with "what not to build" as the main discipline. Notion is for team wikis and databases, Obsidian for people
   who want to build their own system from Markdown and plugins. On Tana and Roam they say little in primary sources
   beyond "I couldn't care less about how many people other competitors have".
4. **For pile.** Much of the philosophy fits pile's day-as-spine better than it fits Heptabase's own UI: pile's day is
   a *temporal* contextual layer where Heptabase's whiteboard is a *spatial* one, and both answer the same problem.
   pile **adopts** the "one stage first", "what not to build", context-over-visualisation and "ship a method, not
   just a tool" lessons; **adapts** atomisation (as stemming a selection, and sentence-titled stems) and the
   meta-app idea (which pile's agent-built views already are, on files instead of a card database); **avoids** the
   proprietary card store, a freeform canvas as the spine, and AI that does the thinking for you in a learning loop;
   and **differs deliberately** on files (Alan argues Markdown can't carry the metadata; pile's answer is not to put
   metadata in files at all).

---

## 1. What Heptabase does and believes

### 1.1 The mission, and where it comes from (2020–21)

- **Vision in one line (since 2023):** "We want to create a world where anyone can effectively establish a deep
  understanding of anything." ([05](https://wiki.heptabase.com/the-roadmap)) Earlier wording: "a contextualized
  knowledge internet, and an ecosystem of tools surrounding this knowledge internet, to augment the individual and
  collective intelligence of knowledge workers" ([04](https://wiki.heptabase.com/the-knowledge-lifecycle)).
- **Ten-year goal, stated before the company:** "to design and build a truly universal Open Hyperdocument System and
  build on that system the next generation of the Internet" ([01](https://wiki.heptabase.com/the-context)). The OHS is
  Engelbart's term; Heptabase was first called "Project Meta" (the 2022 Recap links to
  `medium.com/heptabase/my-vision-project-meta-…`; a Reddit user "used it back when it was Meta",
  [AMA](https://www.reddit.com/r/IAmA/comments/17colc2/i_am_alan_chan_cofounder_of_heptabase_a_visual/)).
- **Methods and tools co-evolve.** "Once you incorporate a certain method and philosophy of doing things into the
  design of the tools, when you popularize the tools, you also popularize the methods and philosophy." Tools were
  chosen over education reform because they "iterate and scale faster" (01).
- **The city metaphor.** Today's internet "has no strong message, but a lot of noise"; "A good internet conveys
  ambition, not anxiety." You can't build a city on an empty island; you "find a special need that people are
  unsatisfied with within the old city" and win people on one stage of the lifecycle, after which "they'll discover
  how this stage is also fully integrated with all the other stages" ([02](https://wiki.heptabase.com/a-new-city)).
- **The lineage** ([03](https://wiki.heptabase.com/a-forgotten-history)):
  - *Engelbart*: augmenting collective IQ; Dynamic Knowledge Repositories; NLS; the OHS, "still has not been
    implemented on the Internet as we know it today".
  - *Nelson*: linear writing is "a shackle to the mind"; decouple content from narrative structure; transclusion;
    links "saved bi-directionally". Quoted approvingly: "Markup must not be embedded. Hierarchies and files must not
    be part of the mental structure of documents. Links must go both ways."
  - *Kay / Victor*: the computer as a "dynamic medium"; "To create great ideas, we need great representations"; most
    people "still using computers to simulate old media" ("A PDF is an analog of paper").
  - Xanadu is the cautionary tale: "haphazard design process, poor management skills, and lack of attention to market
    needs … the longest-lasting Vaporware in the history of technology."
- **Name.** "Heptapod + Knowledge Base", after the aliens in Ted Chiang's *Story of Your Life* who use "a visual
  language that connects events from the past, present, and future" (Reddit AMA).

### 1.2 The knowledge lifecycle and the three principles (2021)

From [04](https://wiki.heptabase.com/the-knowledge-lifecycle):

- **Lifecycle:** "exploring → collecting → thinking → creating → sharing." Example: explore online, collect into a
  notes app, think on a whiteboard, create in a writing tool, share back to the internet. "The drawback to the process
  is that I'm constantly switching tools. The context of an idea is scattered across different tools … Humans have bad
  memories."
- **Three dimensions to optimise:** information interoperability, context retrieval, collective knowledge creation.
- **Interoperability, two rejected approaches:**
  1. "increase the capabilities of a single piece of software" (Notion's many features, Obsidian's plugins): "steep
     learning curve, reduced usability, and fragmented focus … endless plugin extensions can quickly become hard to
     manage";
  2. "integrate multiple tools through APIs" or the file system: copying data means you never get "using one tool
     inside another", and sharing one database "without a universal protocol" risks corruption.
- **Their three principles instead:** one data format for all software; one universal protocol for processing it;
  "Software should be as decoupled from data as possible, avoiding direct data ownership."
- **Cards and Meta Apps.** "All data are 'cards'" (notes, PDFs, videos … "compounds, gene sequences"). Meta Apps read
  and write card metadata through one protocol; Heptabase is "the operating system that carries these Meta Apps and …
  the browser that opens Meta Apps and cards." Journal and Whiteboard are the first two Meta Apps; "Whiteboard does not
  own the cards' contents but store the cards' spatial attributes."
- **Context retrieval.** "When you see an idea, you should be able to find how it was created and in what context it
  was used." Collecting must be "fast" (Journal: "pour ideas into it anytime without creating an actual note");
  thinking and creating must be "visual" (Whiteboard). "When you see a card, you can trace when it was created, what
  other cards have mentioned it, what whiteboards it appears on, and its position in different mental frameworks."
- **Collective knowledge, against shared workspaces.** Notion/Miro-style shared spaces (1) force one top-down
  information architecture, (2) pile everyone's thinking into one place so "It's hard to know which documents are
  outdated", and (3) cause groupthink "when entering real-time collaboration before the ideas from individuals get
  matured". Heptabase's answer: "bottom-up 'asynchronous sharing' based on 'personal workspace'"; share "an entire
  thinking context", not an idea.

### 1.3 The roadmap as layers (2023)

From [05](https://wiki.heptabase.com/the-roadmap), four stages, each building layers of the OHS:

| Stage | Lifecycle gap closed | Layers | What the layer is for |
|---|---|---|---|
| 1 Contextualize Your Brain | collect → think → create | **Contextual** (whiteboards), **Descriptive** (tags, properties) | "visualization is only a means. Its real purpose is to trace each card back to its thinking context in different whiteboards" |
| 2 Contextualize Outer Sources | explore → collect | **Annotation** (PDF, video, web highlights), **Integration** (Readwise, "card aliases" for third-party data) | bring outside knowledge into your context so you can "trace the sources of these important ideas" |
| 3 Contextualize Collective Knowledge | share → explore | **Communication** | "comprehension-driven", unlike social media ("expression-driven") and work tools ("conclusion-driven"); "multiple people (including AI)" |
| 4 Contextualize Application Ecosystem | (all) | **Application** | cards as programs on a whiteboard; "A whiteboard and all the cards on it will add up to a software that users build themselves" |

- **What they did *not* build early, and why:** "we did not spend too much time on creating common whiteboard
  product features such as handwriting, shapes, lines, styles, etc., but focused on … the reuse of cards in multiple
  whiteboards, bidirectional linking between cards and the whiteboard, hierarchical structure between whiteboards,
  grouping and indexing …" (05).
- **Tags and properties are for stage 4 too:** their "important long-term purpose" is letting third parties build
  software on the card system (05).
- **R&D stance:** "a market-driven R&D logic, using continuous product iteration and extensive conversation with
  users" (05). Restated in 2024: "the real problem we want to solve is to unbundle data, computations, and view
  components from an app, where end users can easily create and publish useful computations and view components
  (with the help of AI) on top of Heptabase's card database. MetaApp is purely a form of bundling computations and view
  components that are related to the same context" ([AMA 2024-08](https://wiki.heptabase.com/ama-2024-08)).

### 1.4 Sense-making: cards as atoms, whiteboard as context

- **Atomisation is the method.** "Real deep understanding doesn't come from the 'relationship between two books' but
  from the 'relationship between all the concepts in these two books.'" Connecting two long book cards "is almost the
  same as putting them in the same folder"
  ([Learn & research a topic](https://wiki.heptabase.com/the-best-way-to-acquire-knowledge-from-readings)).
- **Five steps:** highlight while reading → dissect into granular concepts (select blocks, drag out into a card) →
  map relationships (merge duplicates, split large cards) → group into named sections → integrate with concepts from
  earlier books (same page). Then paste links to the concept cards back into the book card, so the source reads as a
  list of its ideas.
- **Titles are sentences.** "I always describe the concept in one sentence and use that sentence as the title";
  "Engineers' subculture" is a bad title, "Engineers who find BASIC easy to learn formed a subculture that is
  influencing the world of education…" a good one (same page). "Atomic note-taking does not mean you cannot have long
  notes. It means that each concept card should only contain one concept and be supported by its content."
- **The process is the value, not the artefact:** "what's truly valuable is not the final whiteboard you produce, but
  the thought process you invest while establishing the knowledge structure and titling each concept card … Only after
  going through this process does the knowledge truly become your own" (same page). "On the surface, I spent hours
  taking notes, but in reality, I spent those hours learning and thinking" ([vs Notion vs Obsidian](https://alanchan1209.medium.com/heptabase-vs-notion-vs-obsidian-3d1740c7745)).
- **Pipeline:** literature cards (source) → concept cards (understanding) → output cards, "linearly reassembling these
  concept cards" into an article (Learn & research a topic).
- **Two insights behind the whiteboard:** "humans think much better when they think visually" and, less obviously,
  "to gain a deep understanding on a topic through visual thinking, you need to first atomize the concept"
  ([Ness Labs](https://nesslabs.com/heptabase-featured-tool)).
- **Timing.** The whiteboard is for "when you already have some information and a rough understanding of it." Start a
  topic with one card, keep adding to it, and break it down when you notice concepts and their relationships:
  "Recognizing these relationships is the optimal moment to start utilizing the whiteboard"
  ([Capture ideas & knowledge](https://wiki.heptabase.com/three-ways-to-make-sense-of-your-fleeting-thoughts-in-journal)).
- **2025 reframe of the whiteboard:** "The true nature of a whiteboard is that it's a giant, borderless desk … The
  size of your desk determines how much information you can see at once, which in turn influences how far your
  thinking can reach." Moving between pages of a book takes seconds and breaks flow; glancing across a board takes
  milliseconds ([The Best Way to Use AI for Learning](https://medium.com/heptabase/the-best-way-to-use-ai-for-learning-762c3467bdf1)).
- **Three capabilities of modern tools** (2022): whiteboard = "deep understanding of a topic in a spatial context";
  bi-directional link = "moving and filtering information from one textual context to another"; card transclusion =
  "reusing information in multiple spatial contexts." Research "usually requires moving, filtering, and reusing
  information from one context to another." And a warning: powerful features make it "easy to result in a giant
  bi-directional linked graph or a messy whiteboard with hundreds of cards without knowing how to use them"
  ([How to do research…](https://alanchan1209.medium.com/how-to-do-research-with-modern-note-taking-tools-4be8e0414653)).

### 1.5 Why not documents, graphs, folders, or databases

Their stated objections, in one place:

| Rejected | Their objection | Source |
|---|---|---|
| Long documents (one note per book) | Visualising them adds nothing; concepts, not books, are the unit of understanding | Learn & research a topic |
| Linear writing | Forces a sequence, drops what doesn't fit, one narrative for all readers (Nelson) | 03 |
| Folders, graphs, relational databases | "most of these tools put too much focus on how you store your notes (e.g., folders, graphs, relational databases, etc.) and neglect … **acquisition** … **retention** … **application**" | Learn & research a topic |
| Linking everything | "excessive use (linking everywhere possible) might obscure genuinely important connections"; the official advice for journals is to move content to cards or place journals on a board, links only "if you're confident" | Capture ideas & knowledge |
| All-in-one feature piles; plugin ecosystems | Learning curve, usability, no feature excellent, plugins unmaintainable | 04; Ness Labs |
| Markdown files as the interop layer | "there are tons of features that Markdown doesn't support, so people will add extra metadata … if you open these files with different apps, they still won't know how to handle this metadata, or they might handle it differently and break things, as there's no common protocol" | Ness Labs |
| APIs between apps | Can't guarantee both sides; slow; for Heptabase's own API, "releasing APIs too soon could lead to frequent breaking changes … and expose more attack surfaces" | Ness Labs; AMA 2024-08 |
| Shared real-time workspaces for research | Top-down structure, stale documents, groupthink | 04; Ness Labs |
| AI that summarises so you skip thinking | "Learning is one of those domains where 'outsourcing' is meaningless. Having AI solves 100 math problems for you won't make you better at math" | AI for Learning (2025) |

### 1.6 How the vision shaped product order

Dates from the [2022 Recap](http://web.archive.org/web/20251018211445/https://medium.com/heptabase/to-heptabase-users-2022-recap-82b1e188ef8c),
[1.0](https://wiki.heptabase.com/version-one), [Ness Labs](https://nesslabs.com/heptabase-featured-tool) and the
Reddit AMA:

| When | What | Lifecycle stage, and the reason they gave |
|---|---|---|
| May 2021 | Development begins ("began developing Heptabase in May 2021", Reddit) | — |
| 2021 | v1: "a pure local tool" with whiteboards and cards; 8 months of closed alpha | **think**: "We have been working on the 'thinking' part since 2021" (Ness Labs) |
| Sept 2021 | Company founded (1.0) | — |
| Jan 2022 | Cross-device sync, "encrypted at rest and in transit"; public beta begins | Users "wanted to use it across multiple devices" |
| Feb 2022 | Right sidebar for references while writing | **create**: users "found it hard to turn [whiteboards] into writing" |
| Mar 2022 | Whiteboard: fit-to-content, tidy up, drag blocks out into cards, arrows | **think**: "make our whiteboard as intuitive as possible" |
| Apr 2022 | Command palette, global search | "when you have thousands of notes, it's not enough to rely purely on visual memory" |
| May 2022 | Nested and linked whiteboards | Many whiteboards need organising |
| **Jun 2022** | **Journal** | **collect**: "users don't want to create cards for fleeting ideas. They want a place to dump their thoughts without polluting the Card Library." It "adds the time dimension to our knowledge base." It replaced an earlier "Timeline" feature, designed on a whiteboard from user feedback (How to do research…) |
| Jul, Dec 2022 | Editor upgrades (tables, toggles, block links) | **create** |
| Sept 2022 | Sections; text elements | "it's hard to see the big picture" with hundreds of cards |
| Oct 2022 | Real-time sync after rebuilding the backend for three months | Conflicts in the first sync |
| **Nov 2022** | **Journals on whiteboards** | "many users used it to plan their days and weeks" |
| Dec 2022 | PDF cards with annotation | **collect** for researchers |
| 2023 | Web app (Jan), capture-only mobile (Mar), full mobile (Aug), tags as databases, mindmaps, Readwise, 1.0 (Aug 31) | **collect → think → create** |
| 2024 onwards | Collaboration, "making Heptabase collaborative while maintaining its offline-first capability" (AMA 2024-11); AI; today "Real-time collaboration … for free" and a CLI "works with Claude Code, Codex" ([homepage](https://heptabase.com/)) | **share → explore** ("will work on the 'sharing' and 'exploring' parts in 2024", Ness Labs) |

- **Planned but not in 1.0:** an Inbox for the Journal, because it "does not clearly distinguish between ideas that
  need further development and those that are only useful in the moment"; single-card edit history; more exports;
  AI "while safeguarding their data" ([1.0](https://wiki.heptabase.com/version-one)). Spaced repetition was announced
  for 2023 (they sponsor Andy Matuschak) in the 2022 Recap; whether it shipped is outside this slice.
- **Individuals before groups, on purpose:** "We currently only focus on the individual use case because we want to
  make sure everyone is first equipped with the best tool for independent thinking before we build the communication
  layer" (Ness Labs).
- **How they triage requests:** two mental models, switched back and forth ("co-evolution"): which lifecycle stage a
  request belongs to, and which system layer (Ness Labs). And: "we need to have clear guidelines on 'what not to
  build' … we won't build anything that's not helpful for this purpose until we solve this problem really, really
  well" (Reddit AMA).
- **Against designing the perfect system first:** "The most challenging part of this approach is to resist the urge to
  try to design a perfect system from the start and admit that there are still things you don't know" (Ness Labs).
- **"Heptabase 1.0 has only completed about 10% of the company's vision"** (1.0, 2023).

### 1.7 Positioning

- **vs Notion and Obsidian** ([Aug 2023](https://alanchan1209.medium.com/heptabase-vs-notion-vs-obsidian-3d1740c7745)):
  read each product's own homepage. Notion: "wikis, documents, and projects"; "the collaborative database is the core
  feature". Obsidian: "sharpen your thinking", "private" and "flexible", built on "All notes are Markdown files" and
  YAML-parsing plugins, so "you can choose the plugins you want to combine and build your customized productivity
  system." Heptabase: "make sense" twice; "all features in Heptabase revolve around the 'whiteboard'"; "You won't need
  to spend time figuring out how to set up a productivity system."
- **Learning tool, not note-taking tool:** "only by positioning the product as a learning tool can we truly focus on
  'helping users learn better' rather than 'helping users take more notes or build a productivity system.'" Compare
  products by "What kind of workflow does this product aim to provide?", not features (same essay).
- **Opinionated on purpose:** "We're not trying to build the best PKM product (if such a thing even exists)" …
  "this workflow is opinionated, people who like it stick with it and find Heptabase 10x better than other
  alternatives, while people who don't like it will go on to use other PKM products" ([AMA 2024-08](https://wiki.heptabase.com/ama-2024-08)).
- **"Think about when Notion and Figma have a baby"** (Reddit AMA).
- **Roam** appears only as a fellow "modern tool" (How to do research…; 01 credits "Notion and Roam" with carrying
  productivity methods). Their graph critique (§1.5) is the implicit answer.
- **Tana**, asked about its larger team: "I couldn't care less about how many people other competitors have. We have a
  vision, a product that's constantly improving toward that vision, and a small team" (AMA 2024-08). Tana's own
  [2026 comparison](https://tana.inc/blog/best-heptabase-alternatives-2026) (a competitor's framing, not a fact about
  Heptabase) draws the line as "a canvas you place and maintain yourself" versus "connected context that builds itself
  from your work and answers questions from AI agents".
- **Design-driven, Apple as the bar:** "what Heptabase aims to achieve is an Apple-level product experience. If the
  majority of users can get into the flow of thinking as soon as they open the product, then Heptabase is ready to
  release its version 1.0" (1.0).
- **Tagline drift:** 2022 YC listing "The visual note-taking tool for learning complex topics" (wiki index); YC page and
  homepage today "An intelligent, visual knowledge base for learning complex topics … Master anything you learn. Do
  your best research with AI." The 2025 essay says the site "has always carried the slogan: 'Make sense of complex
  topics.'"

### 1.8 Company stance

- 3 → 6 people in two years; "a smaller team has a higher execution speed"; ~$1.7M seed (YC, HOF, Kleiner Perkins,
  Moving Capital) unspent: "we have been cash-flow positive since our first year … revenue … growing at a rate of at
  least three times each year without any marketing spend" (1.0, Aug 2023). YC now lists 10 people, Manchester.
- Sustainability as a user promise: "a sound financial situation will allow users to use Heptabase more confidently,
  without having to worry that poor company operations will force them to relocate the notes" (1.0).
- Individuals pay for everything: "we have sustained our entire business by solely serving individual users";
  "supporting a multi-user use case is not equivalent to 'selling to businesses'" (Reddit AMA).
- Stack (Oct 2023): "React + Redux + Electron. I don't think we'll use this tech stack forever" (Reddit AMA).

---

## 2. Why: the problem each idea answers

| Idea | Problem it answers (their words) |
|---|---|
| Lifecycle | Context lost between tools; "Humans have bad memories" (04) |
| Cards as the one data format | Interop by copying or APIs is costly and lossy; plugins sprawl (04) |
| Meta Apps own only metadata | Each app stays simple, yet data isn't trapped (04); later: unbundle "data, computations, and view components" (AMA 2024-08) |
| Whiteboard as contextual layer | Recall: "trace each card back to its thinking context" (05); review "in their original whiteboard context" (Capture ideas) |
| Atomic, sentence-titled cards | Long notes can't be related; titles must recall the idea months later (Learn & research) |
| Journal | Capture friction; fleeting ideas "polluting the Card Library" (2022 Recap) |
| Personal before collective, async sharing | Groupthink and stale shared docs (04) |
| Comprehension-driven communication | Social is expression-driven, work tools conclusion-driven; neither builds understanding (05) |
| One stage first ("market niche") | You can't build a city on an empty island (02); Xanadu never shipped (03) |
| "What not to build" | Thousands of requests, "a lot of noise in this market" (Reddit AMA) |
| Out of the box, no setup | "putting too much focus on note format or structure can be a barrier to effective learning" (vs Notion vs Obsidian) |
| AI as tutor, not ghostwriter | AI makes hard primary sources reachable; outsourcing learning is "meaningless" (2025) |
| Profitable, small | Users shouldn't fear having to move their notes (1.0) |

---

## 3. Lessons for pile

pile's stance, for reference: the day page is the spine and notes stem from it with one gesture, never a filing
decision (`docs/PLAN-stems.md:11-24`); structure is computed from names and links, never written into notes
(`PLAN-stems.md:34`, S-I3); "Your files are the truth" (`docs/PLAN-roadmap.md:44-46`); compatibility with other
Markdown tools is an invariant (`docs/PLAN-editor.md:79`, I11); the agent is how pile gets extended, into skills,
triggers and views you own as files (`PLAN-roadmap.md:18-21`); threads are conversations anchored on text
(`PLAN-roadmap.md:22-26`, `docs/PLAN-threads.md:21-38`).

### 3.1 The theory

**L1. Context is the product; visualisation is one means. — Adopt, and say so.**
Heptabase's deepest claim is that the whiteboard's job is context retrieval ("visualization is only a means", 05),
not drawing. pile already has a context layer, but it is *temporal*: every stem has a parent day
(`PLAN-stems.md:12`, `:49-51`), its title bar names that parent and `gp` goes there (`PLAN-stems.md:111-112`), every
line carries its age from the edit log (`PLAN-roadmap.md:74`), threads sit on the text they are about
(`PLAN-threads.md:21-28`). [INFERENCE] This is a coherent answer to 04's "Humans have bad memories" problem, arguably
a cheaper one: the day is captured for free while writing, where a whiteboard's context exists only if you arrange
it. Concretely: put "you always know when and amid what a note was born" in the roadmap's product section
(`PLAN-roadmap.md:10-26`) as the reason for the day-as-spine, and judge stems S4 (`PLAN-stems.md:109-118`) by
whether it answers 04's list: "when it was created, what other cards have mentioned it, … its position".

**L2. The lifecycle as a lens. — Adapt.**
pile's roadmap sorts by outcome buckets (`PLAN-roadmap.md:89-158`) and tests every idea with "is it a piece, or one
person's behaviour?" (`PLAN-roadmap.md:39-40`); that is Heptabase's "which layer" model already. The missing half is
"which stage". [INFERENCE] Mapped onto pile: *collect* = the day page, quick capture (parked,
`PLAN-roadmap.md:286`), clipping; *think* = stems, threads; *create* = notes, export as HTML/PDF
(`PLAN-roadmap.md:84`, D27); *share* = static shares (`PLAN-roadmap.md:171-173`); *explore* = reading and
archived articles (`PLAN-roadmap.md:15`). Most of pile's backlog is *collect* and *think*; *create* and *explore* are
thin. Using the five stages as a column in the backlog would show those gaps without changing the buckets.

**L3. Atomisation: one concept per note, titled by a sentence. — Adapt, as a gesture and a habit, never a rule.**
Heptabase's method makes "drag blocks out into a new card" the core move (Learn & research, step 2). pile's matching
gesture is **stemming a selection**, `Space n` / ⌥⌘N, which moves the lines into a new note and leaves a link
(`PLAN-stems.md:95-107`), and it is on hold (`PLAN-stems.md:7`, `:14-15`). Heptabase's own timing advice (start
with one card, break it down "when you notice concepts and their relationships", Capture ideas) is exactly pile's
"keep writing in the day, or stem a note off it" (`PLAN-stems.md:11`). So:
- S3 is the single feature from this whole slice with the most leverage; it is the "extract" step of their method in
  pile's model.
- **Sentence names.** Heptabase's best-supported craft rule is that the title states the idea. pile's link text is the
  name typed after `[[` (`PLAN-stems.md:42-56`), which allows spaces. [INFERENCE] A stem named with a sentence makes
  the parent day read as a list of its ideas, which is their "paste links back into the book card" step for free.
  This needs only that long names stay comfortable in the `[[` list and the picker, not a new feature. Worth trying in
  daily use before deciding anything (Open question 2).
- **Not a rule.** pile's stems plan is built on the finding that any naming or filing decision while writing slows it
  down (`PLAN-stems.md:19-23`); Heptabase learned the same thing and added the Journal (§1.6). Atomising belongs to
  the later, deliberate pass, not to writing the day.

**L4. Literature → concept → output. — Adapt for reading in pile; Sahil's own corpus fits it.**
Sahil's Obsidian vault had 755 Readwise-style literature notes and most of its 2,696 links lived there
(`docs/research/notes-corpus.md:16`, `:22`): the literature step existed, the concept step didn't. pile's roadmap
already wants archived articles and a reading board (`PLAN-roadmap.md:15`, `:20`) and highlights as queryable
facts (`PLAN-roadmap.md:34`). [INFERENCE] The pile-shaped version: an archived article is the literature note;
selecting a passage and stemming it (L3) makes a concept note with the quote and a link back; a view of "concept notes
that link here" turns the article into its list of ideas (computed, so nothing is written into the article,
S-I3). No new noun is needed; it is stems plus a view.

**L5. Graphs and link-everything are not understanding. — Already have.**
Heptabase warns that over-linking "might obscure genuinely important connections" (Capture ideas) and that tools
which focus on storage structure neglect learning (Learn & research). pile ships no graph view, keeps no index
(`PLAN-stems.md:36`, S-I5), and chose stems because 436 daily notes held only 64 links (`PLAN-stems.md:19-23`).
Keep it that way; nothing in Heptabase's record argues for a graph.

**L6. Reuse in many contexts (transclusion). — Adapt narrowly: backlinks with their surrounding lines.**
Heptabase's third capability is one card on many whiteboards. pile has no transclusion and shouldn't, since an embed
syntax other tools don't read would break I11 (`PLAN-editor.md:79`). The value behind it is seeing a note *in each
place it's used*. pile's `Space l` lists "parent · stems · links out · links in" (`PLAN-stems.md:113-115`).
Heptabase 1.0 shows "the context of backlinks" in an info section (1.0). Adapt: in S4, each link-in row shows the
line around the link (it is found by search anyway, S-I5), so a lasting note in `notes/` shows the days it lived in.

**L7. The whiteboard as a "giant, borderless desk". — Avoid the canvas; take the density point.**
Their 2025 reframe is about how much you can see at once, in milliseconds, without paging. A freeform canvas as
pile's spine would contradict the window model (one document per window, `PLAN-roadmap.md:268`), the files-only rule
(a board is a second representation), and the "core first" history (`PLAN-roadmap.md:60-66`). Obsidian `.canvas`
files already open as text (`docs/research/import-obsidian.md:61`). [INFERENCE] The pile-sized version of the desk is
reading density, not space: the Days view (`PLAN-roadmap.md:147-148`) showing a week of days and their stems in one
scroll, which Heptabase users also asked for ("see a week or more of entries as a single scroll",
[AMA 2024-11](https://wiki.heptabase.com/ama-2024-11)), and several notes open side by side in windows.

### 3.2 The architecture

**L8. Meta Apps over one card store ≈ pile's views over files. — Already have the idea; pile's route is cheaper.**
Alan's stated end goal is to "unbundle data, computations, and view components from an app, where end users can
easily create and publish useful computations and view components (with the help of AI)" (AMA 2024-08), and stage 4
has users building software from cards (05). pile's roadmap says the same with different nouns: pile builds pieces
(facts with sources, views, triggers, skills) and people build behaviours with their agent
(`PLAN-roadmap.md:28-40`); a view is "a file plus computed sections (the day page is one)"
(`PLAN-roadmap.md:35`, `:261`; `docs/research/extensibility.md:20-23`, `:91-93`). And "Whiteboard does not own the
cards' contents but store[s] the cards' spatial attributes" (04) is pile's rule that view state lives in `.pile/`,
never in the Markdown (`extensibility.md:101-102`). [INFERENCE] Heptabase has to build a proprietary protocol, a
sandbox and an API before anyone else can write a Meta App (their API "won't happen this year, and probably not next
year", AMA 2024-08); pile's agent writes views as files today's tools understand. That is the strongest argument this
slice finds for pile's agent-first stance, and worth stating in the roadmap's extensibility section.

**L9. "Markdown can't carry the metadata". — Differ deliberately; pile's answer is already in its invariants.**
This is Alan's explicit case against Obsidian's model (Ness Labs, §1.5). pile accepts the premise (metadata in files,
read differently by each app, breaks things) and rejects the conclusion: it writes almost none into files.
Structure is computed (S-I3, `PLAN-stems.md:34`), thread anchors and authorship live in `.pile/` and the log
(`PLAN-threads.md:13-14`, T-I1, T-I2), the only frontmatter is `id` and `created` (`PLAN-stems.md:59`), and how a
document looks "is decided by its bytes alone" (`PLAN-editor.md:79`). The cost is real: anything that needs typed
properties (Heptabase's descriptive layer) must be derived from text pile can read (tasks, highlights, headings,
frontmatter others wrote: `PLAN-roadmap.md:34`). Keep the stance; write the argument down where people will compare
pile with Heptabase (README or the roadmap's principles), because users will ask.

**L10. "Software decoupled from data, avoiding data ownership". — Already have, more literally.**
Heptabase means apps don't own data *within Heptabase*; the user still can't take the store elsewhere except by export
(Markdown + YAML, Ness Labs). pile's files are the store (`PLAN-roadmap.md:44-46`), so pile meets 04's third
principle against Heptabase itself. Nothing to change; useful in positioning (L15).

**L11. Local first, sync later, encrypt. — Already have; note their order.**
Heptabase's v1 was "a pure local tool"; sync came about eight months after development began (Jan 2022), then a three-month backend rebuild for
real-time sync after conflicts (2022 Recap); collaboration while staying offline-first is still "really hard"
(AMA 2024-11). pile is on the same road with a stronger design up front: sync merged by pile's own Eg-walker over the
log, encrypted on the device (`PLAN-roadmap.md:83`, `:263`). Their conflict-driven rebuild is evidence for pile's
choice to build the oracles and test harness first (Sync 0, `PLAN-roadmap.md:83`).

### 3.3 The agent

**L12. AI as tutor anchored on the passage. — Already have in threads; keep the learning boundary.**
Their 2025 method: quote the confusing passage, ask with the card as context, have the AI quiz you, drag its answers
onto the board so the conversation stays beside the source (AI for Learning). pile's threads start from a selection,
sit on that text, and are notes of their own (`PLAN-threads.md:21-33`): the same shape, with the conversation kept as
a file listed under the day. Their boundary is worth adopting as a stated principle for skills: in a learning loop
the agent explains, questions and quizzes; it doesn't do the extracting and titling for you, because "what's truly
valuable is … the thought process" (Learn & research). That doesn't conflict with pile's agent doing *chores*
(carry-over, reviews, archiving: `PLAN-roadmap.md:30-35`); it separates chores from understanding.

**L13. Where pile goes further than Heptabase on purpose.**
Heptabase's AI chats over cards and you drag results in; its long-term "application layer" is still a plan (05). pile
lets the agent build behaviours as files and reach your pages only as diffs you apply (`PLAN-roadmap.md:18-26`,
`:257`). [INFERENCE] Tana's framing ("a canvas you place and maintain yourself" versus "context that builds itself")
names the axis; pile sits between them: you write and stem by hand (Heptabase's discipline), the agent maintains the
views and chores (Tana's promise), and everything stays a file you can read.

### 3.4 Product order and positioning

**L14. One stage first, then join the stages. — Adopt; pile's stage is "collect", and that's fine.**
Heptabase picked *think* because that is where it could be best (02, Ness Labs), and bolted the day on later as a
capture fix. pile starts from the other end: the day page is *collect*, and *think* (stems, threads) grows out of it.
[INFERENCE] That inversion is pile's differentiation, not a gap: Heptabase's users wanted the Journal to be "a daily
'quick capture and quick review' application" (AMA 2024-11) and Heptabase put it below its whiteboard priorities.
Concretely: the roadmap's "Why the core first" (`PLAN-roadmap.md:60-66`) already says this; add that pile's niche is
the daily page done better than anyone (Typora-grade writing, Vim, byte-faithful, instant on the phone), and that the
other stages join it through stems, threads and views.

**L15. Name the one job, and what not to build. — Adopt.**
"Learning tool, not note-taking tool" and "what not to build" gave Heptabase a filter for thousands of requests
(Reddit AMA). pile has a one-line product (`PLAN-roadmap.md:12`) and a test for pieces (`PLAN-roadmap.md:39-40`), but no
"Not building" list beyond "Not now" (`PLAN-roadmap.md:279-288`), which is about timing. [INFERENCE] A short "pile
doesn't do" list (a canvas, a graph view, a block database, team workspaces, a plugin API in pile itself) would serve
the same purpose and answer the comparisons users will make.

**L16. Ship a method, not just a tool. — Adopt.**
Heptabase's essays, method pages and four-hour unedited screencasts teach a way of working; per 01, popularising the
tool popularises the method, and Papert's word-processor story says the culture around a tool decides whether it
helps (Learn & research). pile's roadmap plans built-in help the agent reads (`PLAN-roadmap.md:126-127`) and
onboarding research exists (`docs/research/onboarding.md`). [INFERENCE] The missing artefact is one page in Sahil's
voice: how he uses pile day to day (write in the day → stem when an idea grows → thread on a passage → a view collects
it), shipped as the welcome page and as the help skill's source.

**L17. Out of the box, no system to set up. — Already have the stance; the agent is pile's way to keep it.**
Heptabase sells "You won't need to spend time figuring out how to set up a productivity system" against Obsidian.
pile's version is that you say what you want in a sentence and the agent writes the behaviour
(`PLAN-roadmap.md:18-21`, `:238-240`). The risk is the same as Obsidian's: a pile with a dozen agent-written views
becomes a system to maintain. Heptabase's "what not to build" applies to what the agent builds too (Open question 4).

**L18. Personal first; share finished thinking asynchronously. — Already have.**
04's case against shared workspaces (groupthink, stale docs) supports pile's single-user design and shares as static
pages "published and updated only when you say" (`PLAN-roadmap.md:171-173`). Their "share an entire thinking context"
suggests one refinement: [INFERENCE] a share of a note could optionally include its stems (rendered as linked pages)
instead of turning links into plain text (`PLAN-roadmap.md:173`); a choice for the shares plan, not now.

**L19. Sustainability as a trust promise. — Adapt.**
Heptabase tells users its finances mean they won't have to move their notes (1.0). pile's version is stronger and
cheaper to state: open source, files you own, and paid setup or hosted sync as the business
(`docs/research/sync-offering.md:33-36`), so the company's fate can't strand anyone's notes. Put that sentence in the
offering, next to the bucket promises (`sync-offering.md:37-40`).

**L20. Inbox for "develop later". — Adapt as a view, not a place.**
Heptabase planned an Inbox because the Journal mixes ideas to develop with ones "only useful in the moment" (1.0).
pile must not add a filing step (`PLAN-stems.md:19-23`). [INFERENCE] Sahil already marks day lines with
`==highlight==` (40 uses in daily notes, `notes-corpus.md:28`); a query section over highlighted and unstemmed lines
in recent days would be the inbox without a place, built from the pieces pile plans anyway
(`PLAN-roadmap.md:34-35`). It waits for views.

### 3.5 Where pile deliberately differs (summary)

| Heptabase | pile | Why pile differs |
|---|---|---|
| Spatial spine: the whiteboard | Temporal spine: the day page | Capture costs nothing; context is recorded without arranging (L1, L14) |
| Proprietary card store; Markdown export | Markdown files are the store; compatibility is an invariant | Files outlive the app; no lock-in (L9, L10) |
| Metadata in the store, read by Meta Apps | No metadata in files; structure computed, state in `.pile/` | Avoids exactly the breakage Alan describes (L9) |
| Block editor | Byte-faithful Markdown editor, Typora-model | Untouched bytes never change (`PLAN-roadmap.md:254`) |
| Meta Apps built by the company; API years away | Views and skills built by your agent, as files | Extensible now, by the user (L8) |
| AI chats; you drag answers in | Agent works in a sandbox; changes reach files as diffs you apply | One writer per file; nothing out of sight (`PLAN-threads.md:13`, `PLAN-roadmap.md:52-53`) |
| Moving to multi-user, real-time collaboration | Single user; static shares | Personal thinking first, as 04 argues, without building a collaboration backend |
| Closed source, subscription | Open source; paid setup or hosted sync | Trust (L19) |

---

## 4. Open questions for Sahil

1. **Un-hold stemming a selection (S3)?** It is Heptabase's central gesture ("drag blocks out into a new card") in
   pile's model, and the stems plan already specifies it (`PLAN-stems.md:95-107`). It currently waits behind sync
   (`PLAN-roadmap.md:95-97`). Bring it forward, or keep it after Sync 0–6?
2. **Sentence-named stems.** Try naming stems as claims ("Engineers who find BASIC easy…") for a few weeks and see if
   day pages read better, or keep short names? If it works, the `[[` list and picker need to stay comfortable with
   long names.
3. **Write a "pile doesn't do" list** (canvas, graph view, block database, team workspaces, a plugin API in pile) in
   the roadmap, as Heptabase's "what not to build"? Which items belong on it?
4. **Should skills have a learning boundary?** Adopt Heptabase's line that in reading and studying the agent explains
   and quizzes but doesn't extract or title concepts for you, while still doing chores? Or leave it to each skill?
5. **A method page in your voice** (how you use day → stem → thread → view) as the welcome page and the source for the
   help skill: write it now, or after views exist so the page can show the whole loop?
