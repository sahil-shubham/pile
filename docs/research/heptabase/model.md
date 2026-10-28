# Heptabase's object model, its flow from journal to writing, and its UI, held against pile

Research for Sahil, 2026-10-28. One slice of `docs/research/heptabase/`; no code or PLAN changes. Heptabase pages were
read on 2026-10-28; the wiki's how-to pages carry no dates, so "accessed 2026-10-28" applies to every wiki link
without one. Videos, newsletters and changelog entries carry their own dates. pile citations are `file:line` in this
repo today. `[INFERENCE]` marks my reasoning; everything else is quoted or paraphrased from the linked page.

Pages read in full: [Getting Started](https://wiki.heptabase.com/getting-started-with-heptabase),
[Use Case and Workflow](https://wiki.heptabase.com/use-case-and-workflow),
[Fundamental Elements](https://wiki.heptabase.com/fundamental-elements),
[User Interface Logic](https://wiki.heptabase.com/user-interface-logic),
[Keyboard Shortcuts](https://wiki.heptabase.com/keyboard-shortcuts),
[Organize knowledge & projects](https://wiki.heptabase.com/organize-knowledge-and-projects),
[Capture ideas & knowledge](https://wiki.heptabase.com/three-ways-to-make-sense-of-your-fleeting-thoughts-in-journal),
[Write essays & papers](https://wiki.heptabase.com/a-simple-method-to-convert-your-thinking-into-writing),
[Collaborate and discuss with others](https://wiki.heptabase.com/collaborate-and-discuss-with-others). Followed where
they added to the model: [Learn & research a topic](https://wiki.heptabase.com/the-best-way-to-acquire-knowledge-from-readings),
[Read PDFs…](https://wiki.heptabase.com/pdf-annotation), [Work with AI](https://wiki.heptabase.com/work-with-ai),
[Founder's Demo](https://wiki.heptabase.com/how-Heptabases-founder-use-Heptabase-for-learning),
[Heptabase 1.0](https://wiki.heptabase.com/version-one), the AMAs of [2024-08](https://wiki.heptabase.com/ama-2024-08)
and [2024-11](https://wiki.heptabase.com/ama-2024-11), the help-centre articles on
[collaboration](https://support.heptabase.com/en/articles/10510497-collaboration-and-permissions),
[publishing](https://support.heptabase.com/en/articles/12121546-publish-a-whiteboard) and
[tag database views](https://support.heptabase.com/en/articles/16627169-how-do-tag-database-views-filters-calculations-and-column-visibility-work),
and the manual transcripts of the three "Fundamentals" videos ([101](https://www.youtube.com/watch?v=HgvR2QkfwG0),
[102](https://www.youtube.com/watch?v=zlGRxZHlDgM), [103](https://www.youtube.com/watch?v=4kwIfzIJ0o0)), which YouTube
serves with the page. `yt-dlp` isn't installed; no subtitles were downloaded.

---

## Summary

| Heptabase idea | Verdict for pile | Where it lands |
|---|---|---|
| Cards live in one library; whiteboards only place them; "which whiteboards, and where" is shown on every card | **Already have** the library (the folder, ⌘P). **Adopt** "where" as the core of S4's connections list: each place that links here, at its line, under its heading | `PLAN-stems.md:109-118` |
| Journal content becomes cards by selecting and dragging or "Turn into new card", into a new card or onto an existing one | **Adopt**: un-hold S3, stemming a selection. It is the same gesture, already specified, including "append to an existing note" | `PLAN-stems.md:95-107` |
| A side panel to read linked cards while you write; ⌥↩ from search puts a result there | **Adapt**: a *peek* card under the line for a linked note (the image-preview and thread-card mechanism), ⌥↩ in the picker, ⌥-click on a link | `PLAN-threads.md:22-24`, `PLAN-v0-core-flows.md:356-367` |
| Writing = paste links to the cards, arrange them as an outline, replace each link with your own words while reading it beside | **Adopt** as pile's writing method; it needs only peek and "insert link" from the picker | §3.4 |
| Whiteboards (infinite canvas), mind maps, arrows, sections | **Avoid** a canvas for now. A note of links under headings is pile's board, already linear, which is where Heptabase's own writing step ends up | §3.1 |
| Tags are types, not topics ("a type system rather than a topic label"); a tag is a table, properties are columns | **Adapt** later as frontmatter plus a table view (L4a query block); never inline topic tags | `research/extensibility.md:84` |
| Calendar of journals on a whiteboard; users ask to scroll a week of journals | **Adopt** a Week view: several day pages in one scroll; an agent thread over that range | `PLAN-stems.md:117`, `research/extensibility.md:41-43` |
| Browser UI: tabs, pinned tabs, tab folders, tab groups | **Avoid** tabs (pile's window shows one document). **Adapt** pinned pages into the planned Recent + Folders sidebar | `PLAN-v0-core-flows.md:80-111`, `research/ui-placement.md:23` |
| Publish a whiteboard as a live, unlisted, read-only link with its sub-whiteboards; quotes inside it are not published; journals can't be shared | **Already have** most of the stance (unguessable path, unshared links become text); **Adapt** "a note shares with its stems" and "day pages never by default" | `PLAN-roadmap.md:171-173` |
| Onboarding: founder-led sessions watching the user's screen; "pick a topic you care about"; three elements and three screen areas; a gallery of real boards | **Adopt** the sessions (already recommended) and the "three nouns" framing; **adapt** the gallery as published example pages; **avoid** the checklist chrome | `research/onboarding.md:27`, `:205-212` |

The one structural difference that explains most of the table: Heptabase separates **content** (a card) from
**placement** (an instance of it on a whiteboard, with position, size, colour, arrows). pile has only content: a file,
and placement is a link written in another file. Everything Heptabase does with placement, pile does with links and
order in text, or not at all (§3.1).

---

## 1. What Heptabase does

### 1.1 The claim the product is built on

- "The design of Heptabase focuses on helping you better 'understand the topics you care about,' rather than simply
  'taking more notes.'" ([Getting Started](https://wiki.heptabase.com/getting-started-with-heptabase))
- "All your cards, whiteboards, and tags collectively form a 'knowledge network,' and Heptabase serves as the
  'browser' for this network. Therefore, the UI logic of Heptabase is similar to a browser, rather than a traditional
  folder." (same page)
- Three use cases, each with a named audience: learning topics (knowledge workers, students, readers), making sense of
  a project's data and literature (industry, academic, creative project leaders), and "plan and reflect on your life,
  sorting out your thoughts and emotions" ([Use Case and Workflow](https://wiki.heptabase.com/use-case-and-workflow)).
  Each use case links to the 3–6 workflow pages that serve it; the life use case gets only two (capture, organize).

### 1.2 The objects

| Object | What it is | Who owns it | Facts worth keeping | Source |
|---|---|---|---|---|
| **Card** | "Your note, as well as a container for knowledge and ideas." Kinds: Note, Journal, Highlight, plus imported PDF, Video, Audio, Image cards; Web cards since 2026-03 | The Card Library | `/` inserts blocks (headings, lists, to-dos, toggles, tables, media, PDFs, code, math, dates); `@` mentions other cards | [Fundamental Elements](https://wiki.heptabase.com/fundamental-elements#card), [newsletter 2026-03-24](https://wiki.heptabase.com/newsletters/2026-03-24) |
| **Card Library** | Every card, as an app with a grid view | — | "All cards are stored in the Card Library App." Removing a card from a whiteboard "removes its appearance on that whiteboard; deleting it from Card Library affects the card itself" | [Fundamental Elements](https://wiki.heptabase.com/fundamental-elements#card), [Shortcuts](https://wiki.heptabase.com/keyboard-shortcuts#organizing-whiteboard-objects) |
| **Whiteboard** | "Your space for thinking … an unlimited desktop for placing cards" | — | "**Whiteboards do not own cards**." "**The same card can be placed on multiple whiteboards at the same time.**" A card's Info lists its whiteboards; clicking one "will automatically open the whiteboard and focus on the location of the card" | [Fundamental Elements](https://wiki.heptabase.com/fundamental-elements#whiteboard) |
| **Sub-whiteboard** | A whiteboard placed inside another; also "a link to whiteboard" from one topic to another | Its parent whiteboard | Top-level whiteboards sit on a "Map … an entry of your memory palace" (2024-01-20); "Rename Map to Whiteboard" (v1.57.1, 2025-06-04); `⌥⇧3` now "opens the whiteboard map" | [102 video](https://www.youtube.com/watch?v=zlGRxZHlDgM) 2:34 and 3:27, [changelog p.2](https://wiki.heptabase.com/changelog/page/2), [Shortcuts](https://wiki.heptabase.com/keyboard-shortcuts) |
| **Text element** | Text on a whiteboard that is *not* a card | The whiteboard | "When we create this text element, it doesn't appear in the card library, and we can delete it with backspace, and that will fully delete" it (⌘-double-click) | [101 video](https://www.youtube.com/watch?v=HgvR2QkfwG0) 6:17 |
| **Section** | A titled group of objects on a whiteboard (⌘G, tool `G`) | The whiteboard | "Even when zoomed out significantly, you can clearly see section titles." The table of contents of a whiteboard is its sections | [Organize](https://wiki.heptabase.com/organize-knowledge-and-projects), [UI Logic](https://wiki.heptabase.com/user-interface-logic#right-sidebar) |
| **Mind map** | A tree of nodes on a whiteboard; any card can become its centre ("right click to open the mindmap toggle") | The whiteboard | Nodes are text; Tab makes a child, Enter a sibling; a node can be turned into a card; "connect mindmap node to anything" (2023-08-08); folding and a vertical layout (2026-03-24) | [101 video](https://www.youtube.com/watch?v=HgvR2QkfwG0) 15:41, [Shortcuts § Mindmaps](https://wiki.heptabase.com/keyboard-shortcuts#mindmaps), [Roadmap](https://wiki.heptabase.com/roadmap), [newsletter 2026-03-24](https://wiki.heptabase.com/newsletters/2026-03-24) |
| **Connection** | An arrow between whiteboard objects (tool `C`) | The whiteboard | Labels on arrows and curved/stepped arrows are shown in a third-party tutorial ([Hamilton](https://www.youtube.com/watch?v=6jN64VcVoHA)); the wiki only says "draw arrows to connect cards and other objects" | [Fundamental Elements](https://wiki.heptabase.com/fundamental-elements#basic-operations-1) |
| **Journal** | One journal card per day | The owner only (journals can't be shared) | "Help you quickly capture fleeting ideas without worrying about where to put them." `⌘⇧D` today, `⌘⌥[` / `⌘⌥]` previous/next day; a **Task** panel lists to-dos due that day; mobile: a calendar button opens today, voice notes are saved as audio in the day and transcribed | [Capture](https://wiki.heptabase.com/three-ways-to-make-sense-of-your-fleeting-thoughts-in-journal), [UI Logic](https://wiki.heptabase.com/user-interface-logic), [Shortcuts § Journal](https://wiki.heptabase.com/keyboard-shortcuts#journal), [Collaboration](https://support.heptabase.com/en/articles/10510497-collaboration-and-permissions) |
| **Calendar** | A whiteboard object that "places all your journal cards from the selected time period onto the whiteboard, arranged neatly in a calendar layout" | The whiteboard | Also the way to give AI a date range of journals: put a Calendar on a whiteboard, then chat with the whiteboard | [Capture, Method 1](https://wiki.heptabase.com/three-ways-to-make-sense-of-your-fleeting-thoughts-in-journal#method-1-add-your-journal-directly-onto-a-whiteboard), [Work with AI](https://wiki.heptabase.com/work-with-ai#chatting-with-journals) |
| **Inbox** | Cards made with `⌘N`, on mobile or by the web clipper, "to be organized"; all unfinished to-dos; mentions and replies from collaborators | — | ⌘K on an item adds it to a whiteboard or tag; ⌘↩ moves it to Done, lowering the count; "Remind me" moves it to Later until a date. The 1.0 post had said the Journal "does not clearly distinguish between ideas that need further development and those that are only useful in the moment" (2023-08-31) | [Capture](https://wiki.heptabase.com/three-ways-to-make-sense-of-your-fleeting-thoughts-in-journal#if-you-dont-have-a-specific-topic-yet), [Collaborate](https://wiki.heptabase.com/collaborate-and-discuss-with-others#managing-immediate-tasks-with-inbox), [1.0](https://wiki.heptabase.com/version-one) |
| **Tag** | "Each Tag functions like a table—each card tagged with it represents a row, while properties you define for the tag represent columns" | The Tag app | Property kinds shown: number, checkbox, relation (to cards of another tag), text, select; views: table, kanban (by a select property), filters, sort. Only cards can be tagged, not whiteboards or sections | [Organize § Tags](https://wiki.heptabase.com/organize-knowledge-and-projects#use-tags-with-caution), [103 video](https://www.youtube.com/watch?v=4kwIfzIJ0o0) chapters, [AMA 2024-11](https://wiki.heptabase.com/ama-2024-11) |
| **Highlight card** | A highlight from a PDF, Readwise, Zotero, or (since 2026-03-24) a note card | The Card Library ("All your highlights will be stored in the card library as Highlight Cards") | Draggable onto whiteboards; embeddable in note cards ("Copy link" then "Paste as embed"); `S`/`A`/`D` on a PDF selection highlight / highlight with a note / highlight onto the current whiteboard | [Read PDFs](https://wiki.heptabase.com/pdf-annotation), [Shortcuts § PDFs](https://wiki.heptabase.com/keyboard-shortcuts#reading-and-highlighting-pdfs) |
| **Mention / backlink** | `@` or `[[` inside a card; "you can see all the block-level backlinks in the info section of the card" | — | Shift+Enter in the mention menu inserts an embed instead of a link | [Fundamental Elements](https://wiki.heptabase.com/fundamental-elements#basic-operations), [Shortcuts § Editor](https://wiki.heptabase.com/keyboard-shortcuts#mentions-embeds-and-text-formatting) |
| **Chat** | AI chat and team chat, attached to a whiteboard ("each whiteboard represents a topic … click Chat … to view chats related to this whiteboard") | The whiteboard | Messages can be dragged onto the whiteboard, edited, saved as cards; whiteboards are a "thinking tool", a "topic-based folder" and "knowledge context" for chats | [Work with AI](https://wiki.heptabase.com/work-with-ai#chatting-with-whiteboards), [Collaborate](https://wiki.heptabase.com/collaborate-and-discuss-with-others#whiteboards-as-discussion-channels) |
| **Tab** | Normal tab (card, whiteboard, tag), web tab, pinned tab, tab folder (for pinned tabs), tab group ("Work", "Life") | The left sidebar | A tab group holds its own normal, pinned and folder tabs | [UI Logic § Tabs](https://wiki.heptabase.com/user-interface-logic#bottom-tabs) |
| **Space** | "Each user has a private Space where whiteboards, cards, and tags are only visible to you by default"; collaborators switch Spaces from the top-left menu | The user | Sharing a whiteboard or a card never exposes the whole Space | [Collaboration](https://support.heptabase.com/en/articles/10510497-collaboration-and-permissions) |

Their editor is not Markdown, as their own shortcuts show: `>` then Space makes a **toggle**, and a quote is `"` or
`|` then Space ([Shortcuts § Format as you type](https://wiki.heptabase.com/keyboard-shortcuts#format-content-as-you-type)).
Since the closed alpha it has been "an offline-first desktop application" with cloud sync, web and mobile apps
([1.0](https://wiki.heptabase.com/version-one)); in 2021 a user described "a Backup Everyday button that exports
everything to markdown files" ([MPU Talk, 2021-10-12](https://talk.macpowerusers.com/t/heptabase-for-thinking-and-knowledge-management/25595)).
An API was "not … this year, and probably not next year" in 2024-08 ([AMA](https://wiki.heptabase.com/ama-2024-08));
an MCP server and a CLI followed in 2025-12 and 2026 (`research/extensibility/journals.md:415`).

### 1.3 How an item travels: journal → card → whiteboard → writing

Assembled from four pages; each step is theirs, the stitching is mine.

1. **Capture without a place.** Into the Journal ("without worrying about where to put them"), or `⌘N` / mobile /
   web clipper into the Inbox ([Capture](https://wiki.heptabase.com/three-ways-to-make-sense-of-your-fleeting-thoughts-in-journal)).
   With a clear topic instead: "create a whiteboard for it and add a single note card as your 'starting point'"
   (same page).
2. **Wait for the right moment.** "There isn't a single 'correct' method to use a whiteboard, but there certainly is
   correct 'timing.'" The moment is when you notice relationships among the contents of a growing card: "**Recognizing
   these relationships is the optimal moment to start utilizing the whiteboard.**" (same page)
3. **Turn journal content into cards**, three ways, in their order of preference:
   - Method 1: a Calendar of a period's journals on a whiteboard, for reviews.
   - Method 2: open the journal in the right sidebar of a topic whiteboard, select content, "drag it onto the
     whiteboard. The content will automatically convert into note cards!", or drop it onto an existing card; or
     "Turn into new card" from the block menu.
   - Method 3: `@`-link journal entries to existing cards (e.g. `#friend` cards) and read backlinks later. "Excessive use
     (linking everywhere possible) might obscure genuinely important connections. Thus, we generally recommend using
     methods 1 or 2 … Only consider method 3 if you're confident about correctly using bidirectional links."
4. **Break sources into concept cards** (the reading method, [Learn & research](https://wiki.heptabase.com/the-best-way-to-acquire-knowledge-from-readings)):
   highlight → "select the related blocks and drag them out onto the whiteboard to create a new card" → "always describe
   the concept in one sentence and use that sentence as the title of the concept card" → connect or place near →
   group into named sections → reuse concept cards on other topics' whiteboards. Afterwards the book card gets "links to
   all the concept cards and sections" pasted back into it, so it reads as a list of the book's claims.
5. **Write.** "Select the relevant cards on the whiteboard, copy their links (`Cmd + L`), and paste them into a new
   article card. Then, organize these card links into paragraphs. While writing, you can open these card links in the
   right sidebar to refer to their content, gradually replacing the links with your own text."
   ([Write](https://wiki.heptabase.com/a-simple-method-to-convert-your-thinking-into-writing)). The founder's own
   day: to-dos in the Journal, then the pinned whiteboard of the day's topic; "over the course of a few weeks, the
   whiteboard will go from empty to messy to structured", then a document drafted "on the right sidebar of the
   whiteboard" from copied links ([AMA 2024-08](https://wiki.heptabase.com/ama-2024-08#heptabases-daily-use-case)).

The model as one sentence: **literature cards → concept cards → output card**: "the original content of the
literature cards will gradually be replaced by links to many concept cards", and writing is "linearly reassembling
these concept cards into an 'output card'" ([Learn & research](https://wiki.heptabase.com/the-best-way-to-acquire-knowledge-from-readings#how-to-learn-and-research)).

### 1.4 How they tell people to organise

From [Organize knowledge & projects](https://wiki.heptabase.com/organize-knowledge-and-projects):

- A **two-layer whiteboard structure**: parent whiteboards (Projects, Topics, Life; optionally Books, Courses,
  Thought Leaders), one sub-whiteboard per project, topic or book. "Most notes should be recorded in these second-layer
  sub-whiteboards."
- "Avoid creating third-layer sub-whiteboards until the second-layer whiteboards have more than 100 cards", and use
  sections first. The video says the same as advice for the start: "you don't really need to figure out your
  organization from the very beginning … Once a whiteboard grow big, that's the best time you think about creating the
  sub-whiteboard" ([102](https://www.youtube.com/watch?v=zlGRxZHlDgM), ~22:42).
- "Use whiteboards exclusively for managing all cards related to knowledge and ideas, and only use the 'Tag' feature
  to organize cards with purely archival records (e.g., meeting notes, literature references)." "We recommend using
  whiteboards 95% of the time."
- The 102 video's tab-and-whiteboard approach is now marked "a bit outdated" in favour of this page
  ([Video Tutorials](https://wiki.heptabase.com/video-tutorials)).

### 1.5 What's on screen

From [User Interface Logic](https://wiki.heptabase.com/user-interface-logic) and the
[2025-09-12 newsletter](https://wiki.heptabase.com/newsletters/2025-09-12):

```
┌ Left sidebar ─────────────┬ Tab (card, whiteboard, tag, web) ─────────────┬ Right sidebar ──────────┐
│ Research a topic          │                                               │ Chat · Card library ·   │
│ Apps: Inbox, Journal,     │   the card editor, or the whiteboard canvas   │ Journal · Highlight ·   │
│  Whiteboard, Card Library,│   with its tool bar on the left               │ Table of contents ·     │
│  Tag, Highlight, Chat     │   (Select, Note card, Upload, Connect, Text,  │ Info · Whiteboard       │
│ ───────────────           │    Section, Search, Journal, Calendar,        │ location · Insight ·    │
│ Tabs: pinned, folders,    │    Mindmap, Sub-whiteboard, Shortcut)         │ Task (journal only)     │
│  normal; tab group switch │                                               │ + side panel for cards  │
└───────────────────────────┴───────────────────────────────────────────────┴─────────────────────────┘
          Global: ⌘O search (cards, whiteboards, chats, tags, Google, YouTube)  ·  ⌘K command palette
```

- **Left top, "Apps"**: "think of Heptabase as an operating system … Each App has a specific purpose, and all Apps
  share the same card database."
- **Left bottom, "Tab System"**: a New tab page "similar to Google Search"; tabs behave like a browser's.
- **Right sidebar, "Plugins of the browser"**: panels that depend on the tab. **Info** shows created/edited times,
  "other cards that mention this tab", word count, tags, properties and "all whiteboards that include this card";
  **Whiteboard location** shows "on which whiteboards—and where on them—the current card appears". The **side panel**
  holds cards opened "as a reference … you can keep the cards you'll reference open on the right while writing."
- **Opening has three depths**: popup, tab, side panel. `⌘↩` on a selected card opens a popup; `⌘↩` again in the
  popup opens a tab; `⌥↩` or `⌥`-click adds to the side panel; `⌘⇧↩` opens a tab whose first card is the main one and
  the rest go to its side panel ([Shortcuts](https://wiki.heptabase.com/keyboard-shortcuts#popups-new-tabs-and-the-current-whiteboard)).

### 1.6 The keyboard model

From [Keyboard Shortcuts](https://wiki.heptabase.com/keyboard-shortcuts):

| Family | Keys | Note |
|---|---|---|
| Find and act | `⌘K` palette ("all quick actions and their keyboard shortcuts"); `⌘O` global search; `⌘P` search this whiteboard | In results: `↩` open, `⌘↩` new tab, `⌥↩` side panel, `⌘⇧↩` add the card to the current whiteboard |
| Places | `⌥⇧1`…`7`: Inbox, Journal, Whiteboards, Card Library, Tags, Highlights, Chat | The apps are a numbered row |
| Right panels | `⌘1` Chat, `⌘2` Card Library, `⌘3` the last other panel (defaults to Journal); `⌘⌥\` right sidebar; `⌘\` left sidebar | |
| History and days | `⌘[` / `⌘]` back/forward; `⌘⇧D` today; `⌘⌥[` / `⌘⌥]` previous/next day | Same day keys as pile (§3.6) |
| Card actions | `⌘M` add/move to a whiteboard, `⌘T` tags, `⌘⇧I` to Inbox, `⌘L` copy link, `⌥⇧I` info | One verb per key, everywhere a card is selected (whiteboard, library grid, tag table, inbox) |
| Blocks | `Esc` selects the current block, `↑↓` move the block selection, `⇧↑↓` extend, `⌘⇧↑↓` move blocks, `⌘D` duplicate, `⌘/` block menu, `⌘⇧C` copy as Markdown, `⌘⌥0`–`9` convert block type | A block mode for people without Vim |
| Whiteboard | Single letters pick a tool: `V` select, `C` connect, `N` card, `T` text, `M` mindmap, `G` section, `W` sub-whiteboard; arrows move between objects; tap `Space` for quick look; `↩` edits, `Esc` back to selection, `Esc` again deselects; `⇧1` fit all, `⇧2` fit selection | An Esc ladder: editing → object → nothing |
| Inbox | `↑↓`, `↩` view, `⌘↩` done, `R` remind, `⌘K` actions | A mail-client loop |

"The same shortcut can do different things depending on focus. For example, `Cmd/Ctrl + Enter` can check a to-do in
the editor or send a message in a chat composer." `⌘↩` is their general "go one step further" key: check a to-do,
fold a toggle, open a popup, promote a popup to a tab, mark an inbox item done, send a chat.

### 1.7 Collaboration and sharing

- **Whiteboards are the unit of sharing.** Share → emails → permission. Four levels, each applying "on the current
  whiteboard and all its sub-whiteboards": Can View, Can Chat, Can Edit, Full Access (also invites). Invitees "don't
  need to be paying subscribers" ([Collaborate](https://wiki.heptabase.com/collaborate-and-discuss-with-others#whiteboards-and-cards-as-team-knowledge-bases)).
  Single cards can be shared too; "Journal cards do not support this sharing flow"; embedding a card "does not
  automatically grant collaborators access to it"; collaborators can't import their own cards into a shared whiteboard
  ([Collaboration and permissions](https://support.heptabase.com/en/articles/10510497-collaboration-and-permissions)).
- **Whiteboards are "topic channels".** Chats live on a whiteboard; important messages get dragged onto it, so "new
  collaborators don't need to go through every past message individually; they can first read the organized
  information on the whiteboard and refer back to the chats if necessary." "Content on whiteboards represents the
  team's shared current understanding." ([Collaborate](https://wiki.heptabase.com/collaborate-and-discuss-with-others#whiteboards-as-discussion-channels))
- **Inbox as follow-up list.** Replies, mentions and chats started from your messages land in your Inbox "like
  emails"; Mark as done or Remind me; "Inbox functions as your daily to-do list."
- **Publishing.** A whiteboard gets "a live, read-only link so anyone with the URL can view it. Any sub-whiteboards
  will be published as well." Links "are unlisted, but anyone who has or discovers the URL can view it." Viewers need
  no account. "Publishing does not automatically make every quote or embedded reference viewable … To show an
  excerpt, paste a text copy into a published card." Fixed snapshots are kept only for whiteboards published before
  v1.73.0 ([Publish a whiteboard](https://support.heptabase.com/en/articles/12121546-publish-a-whiteboard)); live
  links arrived 2025-09-12 ([newsletter](https://wiki.heptabase.com/newsletters/2025-09-12)).

### 1.8 The onboarding path, as it changed

- **2021: founder-led sessions.** A user who went through it: they "first learning about me and my expected use of the
  program, then having me share my screen and watch me use it as a new user, and finally showing me how he uses it
  himself." It was required and waitlisted, later "sunsetted … opening 50 slots per week for subscribers"
  ([MPU Talk, 2021-10-12 and later](https://talk.macpowerusers.com/t/heptabase-for-thinking-and-knowledge-management/25595)).
- **The written path**: Getting Started is three use cases, three elements (card, whiteboard, AI chat & actions) and
  three screen areas (left sidebar, right sidebar, global tools). "The above is all you need to know to get started"
  ([Getting Started](https://wiki.heptabase.com/getting-started-with-heptabase)).
- **Videos by the founder**: 101 (2024-01-03), 102 (2024-01-20), 103 (2024-03-23). 101's first advice: "think about a
  topic that you care about and then create a whiteboard", then double-click to make a card
  ([101](https://www.youtube.com/watch?v=HgvR2QkfwG0) 1:20).
- **The bar for 1.0** (2023-08-31): "ready to use 'out-of-the-box,' with a low learning curve. Users shouldn't have to
  spend much time setting up a productivity system", and "if the majority of users can get into the flow of thinking
  as soon as they open the product, then Heptabase is ready to release its version 1.0"
  ([1.0](https://wiki.heptabase.com/version-one)).
- **2025-12-05 (v1.81.0)**: a **Research a topic** button ("upload … PDFs, YouTube links, documents … and images"; it
  makes a whiteboard of cards and opens chat with suggested questions) and a "New onboarding tutorial" shown as a
  checklist; "Improve onboarding" appears again in v1.81.2, v1.81.5 and v1.82.4
  ([changelog p.2](https://wiki.heptabase.com/changelog/page/2), [UI Logic](https://wiki.heptabase.com/user-interface-logic#top-research-a-topic-and-apps)).
- **The Gallery** (2025-09-12): "One of the most common requests we hear from new users in their first week is: 'Can
  I see how others are using Heptabase …?'" So: published whiteboards, submitted and reviewed
  ([newsletter](https://wiki.heptabase.com/newsletters/2025-09-12), [Gallery](https://heptabase.com/gallery)).

---

## 2. Why: their stated reasons

| Idea | The problem it answers, in their words |
|---|---|
| Library apart from whiteboards | "We believe that knowledge should be reusable across topics": a book whiteboard from two years ago feeds a new business-strategy whiteboard ([101](https://www.youtube.com/watch?v=HgvR2QkfwG0) 4:24). "This is similar to how our brain works - the same concept or knowledge can appear under different topics." ([Fundamental Elements](https://wiki.heptabase.com/fundamental-elements#whiteboard)) |
| "Where on which whiteboard" | Recall. In Apple Notes "we often unintentionally accumulate too many notes without remembering why we initially wrote them"; the whiteboard location lets you "identify nearby cards, and see the relationships between them" ([Capture](https://wiki.heptabase.com/three-ways-to-make-sense-of-your-fleeting-thoughts-in-journal)). "When you revisit them, you can immediately remember how you think even after a long time" ([101](https://www.youtube.com/watch?v=HgvR2QkfwG0) 25:30) |
| Whiteboard only at the right time; start with one card | People feel they should use the whiteboard from the start and don't know how; the value comes once relationships are visible ([Capture](https://wiki.heptabase.com/three-ways-to-make-sense-of-your-fleeting-thoughts-in-journal#foreword)) |
| Atomic concept cards, sentence titles | "Real deep understanding doesn't come from the 'relationship between two books' but from the 'relationship between all the concepts in these two books.'" A sentence title lets you "recall the core concept in the future just by its title"; "Engineers' subculture" wouldn't ([Learn & research](https://wiki.heptabase.com/the-best-way-to-acquire-knowledge-from-readings)) |
| The process matters more than the board | "What's truly valuable is not the final whiteboard you produce, but the thought process you invest while establishing the knowledge structure and titling each concept card and section" (same page) |
| Tags as types | "You don't use tag for researching a topic. You use tag to organize notes that have the same type": meetings, investor updates, feature requests, interviewees, blog drafts, tasks ([103](https://www.youtube.com/watch?v=4kwIfzIJ0o0) 9:23–10:27). On inline tags: "the concept of 'tag' in Heptabase is more like a type system rather than a topic label" ([AMA 2024-11](https://wiki.heptabase.com/ama-2024-11)) |
| Caution with backlinks | Linking everywhere "might obscure genuinely important connections" ([Capture, Method 3](https://wiki.heptabase.com/three-ways-to-make-sense-of-your-fleeting-thoughts-in-journal#method-3-create-bidirectional-links-between-journal-entries-and-existing-cards)) |
| Two layers, sections first | New users "wonder how to maintain clarity and structure as the number of cards and whiteboards increases"; the rule comes from "many years of experience using the product and tons of user interviews" ([Organize](https://wiki.heptabase.com/organize-knowledge-and-projects#foreword)) |
| Browser UI | The data is a network, so navigation is a browser's (tabs, bookmarks, search), not a folder's ([Getting Started](https://wiki.heptabase.com/getting-started-with-heptabase)) |
| Tab groups | "You don't need to search from scratch every time you're working on a similar context" ([102](https://www.youtube.com/watch?v=zlGRxZHlDgM) 25:29) |
| Side panel for writing | The founder's diary cards got merged into articles, so "I asked our engineer to develop the right sidebar feature" ([Founder's Demo](https://wiki.heptabase.com/how-Heptabases-founder-use-Heptabase-for-learning#personal-writing)) |
| Chats on whiteboards | In Slack or Discord "critical information often gets buried by new messages … New collaborators often need considerable time to catch up"; dragging conclusions onto the whiteboard "reduces the friction of documentation" ([Collaborate](https://wiki.heptabase.com/collaborate-and-discuss-with-others#introduction)) |
| Long-form writing later | A good writing tool "is not just about assembling multiple cards. It's about helping users deepen their understanding … through an iterative writing process that involves self-questioning, logical validation, concise explanation of ideas, and structured composition" ([AMA 2024-08](https://wiki.heptabase.com/ama-2024-08#heptabases-plans-for-long-form-writing)) |
| Journal plus Inbox | Journal lets you capture without choosing a place; it then didn't separate "ideas that need further development" from the rest, hence an Inbox ([1.0](https://wiki.heptabase.com/version-one)). Asked for a week-long journal scroll, they agreed but said "I don't think this is the priority" ([AMA 2024-11](https://wiki.heptabase.com/ama-2024-11#heptabases-plans-for-quick-capture-and-quick-review)) |

---

## 3. Lessons for pile

### 3.1 The structural difference, and what pile's "whiteboard" is

pile's nouns are files: the day page (`days/YYYY-MM-DD.md`), its stems (`days/2026-10-14.work.md`), lasting notes
(`notes/Name.md`), and thread notes (`threads/…md`); structure "is computed, not stored" and links are standard Markdown
(`PLAN-stems.md:11-17`, `:32-36`; `PLAN-threads.md:28-29`). There is no placement object, and by I11 there can't be one
beside the file that changes how a page looks (`PLAN-editor.md:79`).

`[INFERENCE]` Heptabase's own pipeline ends in a list: the book card becomes "links to all the concept cards and
sections" (§1.3 step 4), and writing starts as "card links … organized into paragraphs" (step 5). A pile note made of
headings with links under them **is** that end state: headings are sections, links are cards (one note in many such
lists = one card on many whiteboards), nesting is the arrow, and the link text can be the concept's one-sentence claim.
What pile gives up is the 2-D arrangement and the recall that spatial memory gives (§2, "where on which whiteboard").
What it keeps is that the board is already the outline, opens in any Markdown app, and syncs as text.

**Verdict: Avoid a canvas now.** The roadmap has the core first (`PLAN-roadmap.md:60-66`) and canvases are a separate
app's worth of work (Obsidian's canvas and drawing plugins are 12 % of top-100 downloads,
`research/extensibility/obsidian.md:467`). If boards come later, the file to read is JSON Canvas (`.canvas`), which
imported Obsidian vaults already contain and pile today opens as editable JSON (`research/import-obsidian.md:286`,
`:425`); a read-only rendering of one is the smallest step.

### 3.2 Objects, one by one

| Heptabase | pile today | Verdict and the concrete change |
|---|---|---|
| **Card Library** | The folder; ⌘P finds any file with a preview, ⌘⇧F any line (`PLAN-v0-core-flows.md:336-368`); Files sidebar (`:90`) | **Already have.** Heptabase's split between "remove from whiteboard" and "delete from library" is pile's split between deleting a link and File → Move to Trash (`PLAN-v0-core-flows.md:415`). |
| **Info: "which whiteboards include this card", Whiteboard location** | S4 plans `Space l` / ⌃⌘L: parent · stems · links out · links in, links in found by search, nothing cached (`PLAN-stems.md:113-115`); a Connections tab "if `Space l` isn't enough" (`:117-118`) | **Adopt**, and make it the point of S4. For each page that links here, show the linking line and the heading above it (the "section"), and open that page at that line, as text hits already do (`PLAN-v0-core-flows.md:366-367`). That is Heptabase's "focus on the location of the card", in text. Heptabase puts it in the card's Info panel; the Threads tab precedent (`PLAN-v0-core-flows.md:92`) argues for a **Connections** sidebar tab at ⌃⌘4 rather than only a picker. |
| **Text element vs card** (one disappears with its board; the other is reusable) | Day stem `[[.work` lives beside its day; plain `[[Name` is a lasting note in `notes/` (`PLAN-stems.md:12-13`, `:44-52`) | **Already have** the same split, with a better default: the cheap one is tied to its day, not lost. |
| **Journal** | The day page is the spine: today on launch with the caret at the end (`PLAN-v0-core-flows.md:94-95`), ⌘T, ⌥⌘[ ⌥⌘] (`:100`) | **Already have.** Heptabase's journal is one app among seven; pile's is the root everything stems from. Keep that; it's pile's difference. |
| **"Turn into new card"; drag journal content into a new card or onto an existing one** | S3, stemming a selection: `Space n` / ⌥⌘N, lines move into the note, a link stays; an existing note gets them appended (`PLAN-stems.md:95-107`). **On hold** since 2026-10-14 (`:7`, `:14-15`) | **Adopt: take S3 off hold.** Heptabase recommends exactly this (Method 2) over linking (Method 3), and builds its reading method on "select the related blocks and drag them out" (§1.3). pile already specified both halves, including the crash order and undo. |
| **Inbox** (`⌘N` cards "to be organized", Done count) | ⌘N makes a named note in `notes/` (`PLAN-v0-core-flows.md:413`); capture from other apps parked (`PLAN-roadmap.md:286`) | **Adapt, as a computed list, not a state.** `[INFERENCE]` "To be organized" in pile is a day stem or note that nothing links to except its own day. A **Loose ends** list in the Days view or the picker (computed by the same search as links in, S-I5) shows them; linking one from a lasting note is "Done". No inbox file, no flag written. Open question 4. |
| **Calendar of journals on a whiteboard; a week of journals in one scroll** | A Days view "later" (`PLAN-stems.md:117`); Recent + Folders groups days by week (`research/ui-placement.md:23`); views take a date range (`research/extensibility.md:41-43`) | **Adopt a Week view**: the seven day pages of a week in one scroll, each still its own file, for review. Their users asked for it and Heptabase deferred it (§2); pile's day-centred model makes it cheap to be first. Then **adapt "chat with journals"**: a thread started from the Week view gets those days as its context. |
| **Task panel** (to-dos due that day) | Carry-over and reviews as agent-built views; tasks as a query fact (`PLAN-roadmap.md:32-35`) | **Already planned.** Heptabase shows them beside the journal, not in it, as `research/extensibility/journals.md:563-564` found for every tool. |
| **Whiteboards as folders; two layers; sections before a third** | Flat `notes/`; stems of stems by dot-names (`PLAN-stems.md:49-52`); "stems must cost one gesture, never a filing decision" (`:19-22`) | **Already have the philosophy**, and Heptabase arrived at it from the other side: "you don't really need to figure out your organization from the very beginning" (§1.4). Don't add folder UI. |
| **Section** | Headings; the Outline tab (`PLAN-v0-core-flows.md:91`) | **Already have.** Adopt their advice on naming (below). |
| **Concept card titled by one sentence** | A note's name is its file name (`PLAN-stems.md:53-56`); pile writes `[text](path)`, and the text is free to edit | **Adapt.** A link's text can carry the sentence while the file name stays short: `[Engineers who find BASIC easy formed a subculture that shapes education](../notes/basic-subculture.md)`. Nothing to build to allow it; it's worth one line in the welcome page and the `pile` skill. Whether pile should show a note's first `# heading` as its title in the picker and title bar is open question 8. |
| **Mind map** | Nested lists with indent guides (`PLAN-roadmap.md:74`) | **Avoid** as an editor. `[INFERENCE]` A nested list holds a mind map's data; drawing a list as a map is a renderer question for D28's diagram path once a light renderer exists (`PLAN-editor.md` D28). |
| **Connection (arrow)** | Links; list nesting | **Avoid** typed or drawn edges. |
| **Tag = table, properties = columns, kanban by a select** | Frontmatter is read and never rewritten (`PLAN-v0-core-flows.md:113-115`); L4a query blocks with table renderers planned (`research/extensibility.md:84`) | **Adapt later**: a page type in frontmatter (`type: meeting`) and a table view over it is Heptabase's tag database in files. Take their rule with it: types, not topics. **Avoid** inline topic tags; Heptabase itself isn't sure inline "tags" are right (§2). |
| **Highlight card** | `==text==` and coloured `<mark>` in place, from Edit → Highlight or right-click (`PLAN-v0-core-flows.md:416`); highlights named as a query fact (`PLAN-roadmap.md:34`) | **Adapt**: a **Highlights** list computed from the files (every highlight, its page, its line), opening at the line: Heptabase's "locate back to the original" without a second object. A highlight worth keeping becomes a note by S3. |
| **Block-level backlinks** | Links in, found by search with the line (`PLAN-stems.md:36`, `:113-115`) | **Already have** in design (S4). Their warning about over-linking matches your vault: 64 links in 436 daily notes (`PLAN-stems.md:20-21`). Don't push people to link. |
| **Embed** ("Paste as embed", Shift+Enter in the mention menu) | `![[note]]` shows as its source; making it followable is in the import plan's v1 (`research/import-obsidian.md:416`) | **Avoid** transclusion: it adds a second representation of text. Peek (§3.3) covers the need to read the linked note. |
| **Chat on a whiteboard; drag messages onto it; edit the AI's reply** | Threads anchored on a span of a page; the note is the conversation and you edit it (`PLAN-threads.md:21-38`); "putting an answer into the page" in the backlog (`PLAN-roadmap.md:136-137`) | **Already have**, finer-grained: a thread sits on the exact text, not on a whole board. **Adopt** their reason for the next step: the conversation is where understanding is made, the page is where it's kept. "Put into page" (or "stem from answer", S3 on the thread note) is what turns a thread into kept knowledge. |
| **Research a topic** (drop sources → a board of cards + suggested questions) | Behaviours are the agent's, as skills (`PLAN-roadmap.md:39-40`) | **Avoid** as a built-in; it's one person's behaviour by pile's own test. A skill that turns dropped files into notes and a links page is a fine example skill. |

### 3.3 Screen and navigation

| Heptabase | pile today | Verdict and the concrete change |
|---|---|---|
| **Tabs, pinned tabs, tab folders, tab groups** | One document per window; back/forward; a note in a new window with ⌘↩ / ⌘⇧-click / `gD`; one window per file (`PLAN-v0-core-flows.md:88-111`; `PLAN-roadmap.md:268`) | **Avoid** tabs and tab groups. A window per folder and macOS windows already separate contexts. **Adapt pinned tabs** as a **Pinned** group at the top of the Recent + Folders sidebar, which `research/ui-placement.md:23` already lists for later; the founder's daily loop starts from a pinned whiteboard (§1.3). |
| **Side panel for references** (`⌥↩` from search, `⌥`-click, `⌘⌥N` new card keeping the old one beside) | Following a link replaces the page (`PLAN-stems.md:80-84`); the picker previews beside its list (`PLAN-v0-core-flows.md:356-365`); the thread card opens under a line "the way an image preview does" (`PLAN-threads.md:22-24`) | **Adapt as peek.** `⌥`-click a link, Vim `K` on it, or `⌥↩` in the picker: the linked note opens in a card under the line, built like the thread card (the same embedded editor, `PLAN-threads.md:145`), so you can read it or copy from it while writing; Esc closes. This is the one UI piece Heptabase's writing method can't do without, and pile has its parts. Read-only or editable is open question 2. |
| **Search result modifiers** (`↩` open, `⌘↩` tab, `⌥↩` side panel, `⌘⇧↩` add to the current whiteboard) | `↩` this window, `⌘↩` new window (`PLAN-v0-core-flows.md:366`) | **Adopt two**: `⌥↩` peek (above) and `⌘⇧↩` **insert a link to it at the caret**, the pile meaning of "add to the current whiteboard". That turns ⌘P into the way to assemble a links page or a draft's outline. |
| **`⌘L` copy links of the selected cards** | ⌘L is threads (`PLAN-v0-core-flows.md:409`) | **Adapt** under another name: in the connections list (S4), select several and paste them as Markdown links, each relative to the page you paste into. Keep ⌘L for threads. |
| **Right sidebar panels** (Info, TOC, Whiteboard location, Journal, Card Library, Chat, Highlights, Task) | Left sidebar: Files, Outline, Threads, ⌃⌘1–3 (`PLAN-v0-core-flows.md:89-93`) | **Adapt**: one more tab, **Connections** (⌃⌘4), as above. **Avoid** a second sidebar. **Adapt "Journal from anywhere"** (`⌘3` opens today beside any card): `[INFERENCE]` writing to today without leaving a note is real; in pile it's peek on today's page, or the parked capture door (`PLAN-roadmap.md:286`). |
| **Apps row** (`⌥⇧1`–`7`) | ⌃⌘1–3 for sidebar views | **Already have** the idea at pile's size. |
| **`⌘K` palette listing every action with its key** | "No commands here yet" in the picker (`PLAN-v0-core-flows.md:368`); command bar parked (`PLAN-roadmap.md:287`); menus first, every key in a menu (`research/onboarding.md:212`) | **Already decided** in the right order: menus first. Heptabase, Delta (`research/delta.md:38`) and Linear all ship a palette as well; when pile adds one, list commands in the picker rather than a third panel. |
| **Esc ladder and block mode** (Esc selects a block, arrows move it, ⌘⇧↑↓ moves blocks) | Vim gives this to Vim users; 22 commands are key-only for everyone (`research/onboarding.md:24`) | **Note only.** Heptabase gives non-Vim users a block mode; pile's equivalent belongs in the Format menu work (`research/ui-placement.md:19`). |

### 3.4 The writing method, in pile

`[INFERENCE]` Heptabase's §1.3 step 5, with the two additions above:

1. In a note (or a stem of today's page), ⌘P a source note and `⌘⇧↩` to drop a link to it; or paste several from the
   connections list. Order them under headings: that's the outline.
2. On each link, `⌥`-click to peek it under the line; write your own paragraph above it; delete the link when the
   paragraph stands on its own.
3. A thread on the draft (⌘L) is the "self-questioning, logical validation" their AMA says a writing tool should help
   with (§2), anchored to the paragraph it's about.

This needs peek and insert-link only; everything else is built (`PLAN-stems.md:3-6`, `PLAN-threads.md:3`).

### 3.5 Collaboration and sharing

pile has no accounts or collaborators (`PLAN-roadmap.md:57`); shares are one static HTML page per note, in your own
bucket at an unguessable path, "published and updated only when you say, unshared by deleting it; links to notes you
haven't shared become plain text" (`PLAN-roadmap.md:171-173`); sharing threads comes later (`PLAN-threads.md:156`).

| Heptabase | Verdict for pile |
|---|---|
| Quotes and embeds inside a published whiteboard aren't published | **Already have**: unshared links become text (`PLAN-roadmap.md:173`). |
| Unlisted link, no account to view | **Already have** (unguessable path). Take their wording: "anyone who has or discovers the URL can view it." |
| Publishing a whiteboard publishes its sub-whiteboards | **Adapt**: sharing a note offers to include its stems, as one set of pages linking each other. |
| Journals can't be shared | **Adapt** `[INFERENCE]`: day pages and their stems are never offered for sharing by default; the share sheet says so. A day page is the most private thing in a pile. |
| Live links replaced snapshots (v1.73, 2025-09) | **Open question 7.** Heptabase moved to live; pile chose "only when you say". |
| Four permission levels cascading down a whiteboard tree; chats as topic channels; an Inbox for replies and reminders | **Avoid** now: single user, no account. Note for later sharing of threads: the ladder view → comment → edit, scoped to a note and its stems, is the shape to copy. |
| Dragging conclusions out of chats onto the board | **Adopt** as the reason for "put answer into page" (§3.2). |

### 3.6 The keyboard

pile and Heptabase converged on day stepping and history without knowing each other: Heptabase uses `⌘⌥[` / `⌘⌥]` for
previous/next day and `⌘[` / `⌘]` for back/forward; pile uses ⌥⌘[ ⌥⌘] and ⌘[ ⌘] (`PLAN-v0-core-flows.md:98-100`).
Today is `⌘⇧D` there and ⌘T here. Keep pile's.

Worth adopting: the result modifiers (§3.3), and the habit of giving one key one verb across every place a card shows
up (`⌘M`, `⌘T`, `⌘L` work on a selection in a whiteboard, the library grid, a tag table and the inbox). In pile that
means peek, insert-link and open-in-new-window should mean the same in the picker, the connections list, the Threads
tab and on a link in the page.

Worth avoiding: one key with six meanings by focus (`⌘↩`, §1.6). pile already uses ⌘↩ for "send" in a thread and "new
window" in the picker (`PLAN-v0-core-flows.md:366`, `:410`); don't add more.

### 3.7 Onboarding

| Heptabase | pile | Verdict |
|---|---|---|
| Founder-led sessions: learn the person's use, watch them share screen as a new user, then show your own use | Recommended: "five recorded first-use sessions" and a walkthrough with one outsider (`research/onboarding.md:27`) | **Adopt**, in their order. Heptabase did it for a year and kept 50 slots a week after. It fits the paid-setup offer (`research/sync-offering.md:10-11`). |
| "Think about a topic that you care about and then create a whiteboard"; "start with one note card" | pile opens today with the caret at the end (`PLAN-v0-core-flows.md:94`) | **Already have** the stronger version: nothing to choose before writing. The welcome page should say "write here; stem a note when a thread of thought outgrows the day". |
| Getting Started = three elements + three screen areas, "all you need to know" | The mock welcome page opens with "one page a day …, any other page you want, and an agent" (`research/onboarding.md:336`) | **Adopt** the discipline: three nouns (day page, notes and stems, threads) and three places (page, sidebar, picker), nothing more on first contact. |
| Gallery of real boards, because new users ask how others use it | — | **Adapt** once shares exist: two or three published example pages (a day with stems, a links page, a thread), linked from Help → Welcome. |
| Onboarding checklist (v1.81.0) and "Research a topic" | Checklist chrome rejected (`research/onboarding.md:210`); setup at its moment, never at launch (`:211`) | **Avoid** the checklist; no effect on activation was published, and Superhuman's data said zero (`research/onboarding.md:26`). |
| 1.0's bar: "flow of thinking as soon as they open the product" | Launch to typing in 262 ms (`PLAN-roadmap.md:79`) | **Already have** the bar; worth quoting as pile's own test. |

---

## 4. Open questions for Sahil

1. **Boards.** Is a note of links under headings pile's whiteboard for good, or is a spatial view (read-only JSON
   Canvas first) ever in scope? My pick: links pages now; revisit after views and triggers.
2. **Peek.** A card under the line (fits the one-document window and reuses the thread card), read-only or
   editable? Editable means a second open file in the window; `Doc` already refuses two writers per file
   (`PLAN-v0-core-flows.md:110-111`), so it would have to be the same `Doc`. My pick: read-only first.
3. **S3 now?** Heptabase's main capture-to-knowledge gesture is pile's stemming a selection. Take it off hold before
   S4? My pick: yes, S3 then S4 with the Connections tab.
4. **Inbox.** A computed **Loose ends** list (stems and notes nothing links to but their day), or nothing, the day page
   being the inbox? My pick: the computed list, inside the Days/Week view.
5. **Week view.** Seven editable day pages in one scroll (seven files open in one view), or read-only with Enter to
   open a day? My pick: read-only first.
6. **Types.** Frontmatter `type:` plus a table view as pile's tag database, or leave typed collections to agent-built
   views? Either way: no inline topic tags.
7. **Shares.** Update only when you say (today's plan) or live like Heptabase? Include stems with a note? Day pages
   never shareable by default?
8. **Titles.** Show a note's first `# heading` as its title in the picker, title bar and connections list, so
   sentence-titled notes read well while file names stay short? It changes nothing in files.
