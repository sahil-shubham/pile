# Heptabase: reading, sources, highlights and AI, against pile

Research for Sahil, 2026-10-28. Slice: how Heptabase turns reading into notes, how sources (PDF, web, video, audio,
e-book highlights) get in, and everything about its AI: chat, skills, the organizing agent, the tutor, models, privacy
and pricing, where AI sits in the UI and what it may change. No code or plan changes.

**Sources read in full:**
- Wiki: [Learn & research a topic](https://wiki.heptabase.com/the-best-way-to-acquire-knowledge-from-readings),
  [Read PDFs, media, eBooks & webpages](https://wiki.heptabase.com/pdf-annotation),
  [Work with AI](https://wiki.heptabase.com/work-with-ai),
  [Founder's Demo](https://wiki.heptabase.com/how-Heptabases-founder-use-Heptabase-for-learning),
  [AMA Aug 2024](https://wiki.heptabase.com/ama-2024-08) and [AMA Nov 2024](https://wiki.heptabase.com/ama-2024-11)
  (AI sections), and the changelogs for [2026](https://wiki.heptabase.com/changelog/changelog),
  [2025](https://wiki.heptabase.com/changelog/2025) and [2024](https://wiki.heptabase.com/changelog/2024), searched
  for AI, reading and source entries.
- Alan Chan's Medium essay
  [The Best Way to Use AI for Learning](https://medium.com/heptabase/the-best-way-to-use-ai-for-learning-762c3467bdf1)
  (2025-09-26), which the Work with AI page links to. Medium returned 403, so I read it from Medium's own RSS feed
  for the publication.
- The three AI videos from the wiki index. For the first two I fetched YouTube's English captions with `yt-dlp` and
  read them whole:
  - [Organize Your Entire Knowledge Base with AI](https://www.youtube.com/watch?v=BsB7Hr6bFHc), uploaded 2026-07-23,
    7:37;
  - [Upgrade How You Read with AI Skills](https://www.youtube.com/watch?v=UDHKmQhPOWw), 2026-08-14, 8:13.
  - [The Ultimate AI Tutor You Wish You Had](https://www.youtube.com/watch?v=GFiM6hnlkgQ), 2026-03-31, 2:01, has no
    narration (its captions are only "Mhm." and "Hey."), so I describe the tutor from its page,
    [heptabase.com/ai-tutor](https://heptabase.com/ai-tutor).
- Help-centre articles:
  - [What Space content can the AI Agent access?](https://support.heptabase.com/en/articles/13009956), 2026-09-28;
  - [Is my data safe?](https://support.heptabase.com/en/articles/10448141), 2026-09-22;
  - [Plans and pricing](https://support.heptabase.com/en/articles/12990121);
  - [Use your own AI API keys](https://support.heptabase.com/en/articles/10505755);
  - [Heptabase MCP](https://support.heptabase.com/en/articles/12679581), 2026-09-23;
  - [Heptabase CLI](https://support.heptabase.com/en/articles/14715462);
  - [Whole book or long PDF](https://support.heptabase.com/en/articles/16762580);
  - [Video with the AI agent](https://support.heptabase.com/en/articles/11991474), 2026-09-28;
  - [Connect and sync Readwise](https://support.heptabase.com/en/articles/10447319).
- [heptabase.com](https://heptabase.com/) home page.

Everything in §1 and §2 is what those pages say. Anything not stated there is marked **[INFERENCE]**. pile's side is
cited as `file:line` in this repo.

---

## 0. The short version

1. **Heptabase's reading method was the product before AI was.** You highlight a source into one big "literature
   card". Then you drag its blocks out into "concept cards", each titled with one sentence. The source card ends up
   as a list of links to those concepts. pile already has the gesture for this, stemming a selection: the lines move
   to a new note and a link stays where they were (`docs/PLAN-stems.md:14-15`). That gesture is on hold
   (`docs/PLAN-stems.md:7`). Heptabase's method is the strongest argument for building it next.
2. **Every AI answer points back to its source.** Insights, chat answers, skill output and tutor lessons carry
   citations that jump to a paragraph, a PDF page or a video timestamp. pile's threads already find a quote again in
   changed text (`docs/PLAN-threads.md:43-47`). The same mechanism can make citations that land on the exact text.
3. **The AI is placed on the thing you're reading, then its answer goes onto your desk.** You start a chat from an
   object, a selection or the whole board. You can edit the answer, then drag it onto the whiteboard. pile's threads
   are already better at the first half: a thread sits on its text, and the conversation is an ordinary note you edit
   (`docs/PLAN-threads.md:28-32`). The missing half is a single gesture that turns an answer into your own note
   (`docs/PLAN-roadmap.md:136`).
4. **Skills are recipes you write by talking, saved as a card you can read and edit, and run with `/`.** pile plans
   the same thing as `SKILL.md` files (`docs/PLAN-v0-agent-platform.md:75-82`). Heptabase's two reading skills,
   *Break down book* and *Map source claims*, are good first skills for pile to ship.
5. **On privacy, Heptabase is honest and weak; pile is the opposite stance.** Heptabase says plainly that turning
   off Space search "is not a master switch", that there are no per-card exclusions, and that it makes "no blanket
   promise of zero retention, no training". It also keeps a vector index of your content on Turbopuffer. pile pins
   zero retention and never falls back (`docs/PLAN-v0-ask.md:124,135`). The lesson is to copy their candour: write
   pile's own "what the agent can read" page, and say which parts are enforced.
6. **Avoid three things:** the agent that files everything for you (it contradicts stems, `docs/PLAN-stems.md:19-22`);
   two-way sync with Readwise (Heptabase documents the edits it lost); and a growing number of separate AI entry
   points (Insight was added in 2024 and its button removed in July 2025).

---

## 1. What Heptabase does and believes

### 1.1 The reading method (2023, before AI)

From [Learn & research a topic](https://wiki.heptabase.com/the-best-way-to-acquire-knowledge-from-readings). Medium
original 2023-06-28; tutorial update 2024-01-03.

- **The problem:** tools "put too much focus on how you store your notes (e.g., folders, graphs, relational
  databases, etc.) and neglect important aspects of learning such as **acquisition** … **retention** … and
  **application**."
- **The five steps:**
  1. Highlight all important paragraphs while reading.
  2. Dissect the content into granular concepts.
  3. Map relationships.
  4. Group similar concepts.
  5. Integrate with previously known concepts.
- **Step 1 makes one big card per book.** "It doesn't matter which tool you use to create highlights, as long as
  your output is one large card for the book that includes your highlights from different chapters." Kindle and iPad
  highlights come in as an exported Markdown file. For a physical book, you write a note after each chapter.
- **Step 2:** the book card opens in the right split panel, and "I select the related blocks and drag them out onto
  the whiteboard to create a new card." Then: "**I always describe the concept in one sentence and use that sentence
  as the title of the concept card.**"
- **Step 3:** connect the concepts, merge duplicates, split big ones.
- **Step 4:** group concepts into named sections. Sections are named "as carefully as … a concept card because these
  are the things that you recall first."
- **Writing back:** "I will open the original book card … and re-paste the links to all the concept cards and
  sections back onto this book card." Because each link shows its title, a sentence title shows the book's ideas
  without opening anything. Their example of a title that recalls itself: "Engineers who find BASIC easy to learn
  formed a subculture that is influencing the world of education to favor students who are most like that
  subculture", against the bare "Engineers' subculture".
- **The process is the value:** "what's truly valuable is not the final whiteboard you produce, but the thought
  process you invest while establishing the knowledge structure and titling each concept card." Steps 2–4 take "an
  hour to a full day" per book.
- **Atomic notes:** "Real deep understanding doesn't come from the 'relationship between two books' but from the
  'relationship between all the concepts in these two books.'" Atomic doesn't mean short: "each concept card should
  only contain one concept and be supported by its content."
- **Literature → concept → output:** literature cards get "gradually … replaced by links to many concept cards".
  Papers and plans are "linearly reassembling these concept cards into an 'output card'".
- **On tools:** they quote Papert at length on how the word processor changed children's writing. Then: "With
  continued use of the tool … you will start subconsciously adopting the habit of using the learning method."

### 1.2 The founder's own use

From the [Founder's Demo](https://wiki.heptabase.com/how-Heptabases-founder-use-Heptabase-for-learning), written
around mid-2023. The Medium original is dated 2023-07-30.

- He made about 4,000 cards and 180 whiteboards in two years, with one whiteboard per topic: user research, YC
  application, fundraising, pricing, Alan Kay, Bret Victor, Mindstorms…
- Recall: "when notes were saved in visual form on the whiteboard, I could recall forgotten knowledge at more than
  ten times the speed when reviewing."
- On structure: "Many people tend to focus too much on organizing all their notes into a 'perfect structure' … this
  is not only difficult to achieve but also not very meaningful." Structure "is a continuous process".
- "Note-taking itself is not the goal, but a process to achieve your goal."
- His research boards include ***Better Capturing*** (fleeting notes to structure) and ***Better Exploring***
  (external information to fleeting notes). Under them sit ***Journal: Fundamental Research*** ("convert scattered
  journal ideas into useful knowledge cards") and ***Hepta as a Browser: Web Annotation & Read it later***.

### 1.3 Getting sources in

| Source | What Heptabase does | Where it says so |
|---|---|---|
| **PDF** | Drag a PDF in to make a PDF card. Select text to highlight, or ⌘-drag to highlight an area. **Each highlight becomes a Highlight Card** in the card library: it can go on a whiteboard, be embedded in a note ("Copy link" → "Paste as embed"), and locate back to its place in the PDF. | [pdf-annotation](https://wiki.heptabase.com/pdf-annotation) |
| **PDF parsing** | Parsing extracts text, tables, images and formulas, scanned pages included (OCR). Shipped 2025-09-25. It costs no AI credits and has no monthly cap. Limits: 350 MB and 3,000 pages per file. Parsing "does not create Highlight cards". EPUB isn't supported; convert to PDF. | [changelog 2025](https://wiki.heptabase.com/changelog/2025); [pricing](https://support.heptabase.com/en/articles/12990121); [long PDF](https://support.heptabase.com/en/articles/16762580) |
| **Readwise** | A token in Settings → Connections. Checks every 15 s. Highlights appear under Highlights and can be dragged onto whiteboards. Edits you make in Heptabase stop Readwise from updating that text. Deleting in Readwise doesn't delete in Heptabase. They admit: "users have reported cases where edited highlights or notes reverted to earlier content". A fix for "Readwise sync could overwrite highlights and notes edited in Heptabase" shipped 2026-10-27. | [Readwise article](https://support.heptabase.com/en/articles/10447319); [changelog 2026](https://wiki.heptabase.com/changelog/changelog) v1.114.0 |
| **Zotero** | Bibliographic data, PDFs and annotations come into the card library. Beta 2026-02-23. | [pdf-annotation](https://wiki.heptabase.com/pdf-annotation); changelog 2026 v1.84.0 |
| **Web articles** | The [Web Clipper](https://chromewebstore.google.com/detail/heptabase-web-clipper/mlnkfjffdpccejmkcdhhbjfmdfokmkjh) (Chrome) saves "with a single click". "Web articles are stored as note cards." Clipper v1.1 shipped around May 2024; v1.4.0 (2025-03-04) added "Better image capture, capture youtube videos". In 2026 came **web cards** (v1.85, 2026-03-10). In the organize video, a pasted link becomes a web card with "the entire snapshot of the web page … you can actually view this website offline". | [pdf-annotation](https://wiki.heptabase.com/pdf-annotation); changelogs; [organize video](https://www.youtube.com/watch?v=BsB7Hr6bFHc) 4:44 |
| **Mobile share sheet** | "Capture web page content with Share Sheet" (2026-09-03). | changelog 2026, Mobile v1.38.3 |
| **YouTube** | Saved as a video card. Captions are imported, automatically since 2025-11-21. Transcript lines jump to the timestamp. "The AI uses the transcript as context (it doesn't read the raw video)." You can't choose the caption language. | [video article](https://support.heptabase.com/en/articles/11991474); changelog 2025 v1.78.12 |
| **Podcasts, audio, other video** | Search shows and episodes from the new-card button; the episode becomes an audio card (2024-12-09). Heptabase transcribes "with built-in AI models", with a monthly time limit by plan. Bring-your-own-key transcription works with OpenAI keys only (2026-01-07). | [pdf-annotation](https://wiki.heptabase.com/pdf-annotation); [API keys](https://support.heptabase.com/en/articles/10505755) |
| **Research a topic** | A left-sidebar button opens an upload sheet: PDFs, YouTube links or playlists, `.docx`, text, images, and since 2026-07-15 any web link. "Start research on a new whiteboard" puts it all on one board, parses the PDFs and fetches the transcripts. Added 2025-12-05. | [Work with AI](https://wiki.heptabase.com/work-with-ai); changelog 2025 v1.81.0 |

### 1.4 Highlights

- **A highlight is an object, not a format.** Highlight Cards live in the card library, go onto whiteboards, embed
  into notes, and "locate these highlights back to their original content positions"
  ([pdf-annotation](https://wiki.heptabase.com/pdf-annotation)).
- A **Highlight app** in the sidebar lists highlights by source (changelog 2025 and 2026). The whiteboard's
  Highlights panel searches only highlight text: "It cannot filter highlights by book title or source"
  ([Readwise article](https://support.heptabase.com/en/articles/10447319)).
- You can **highlight and annotate text in note cards** too, so a clipped article gets the same treatment as a PDF
  (2026-03-13, v1.86.1). Area highlights can be added as chat context (late 2025). The CLI can "List and read
  highlight cards" ([CLI](https://support.heptabase.com/en/articles/14715462)).

### 1.5 AI, in the order it shipped

| Date | What | Source |
|---|---|---|
| 2024-08 | AMA: AI ideas, priorities and the data stance (§2.2) | [AMA Aug 2024](https://wiki.heptabase.com/ama-2024-08) |
| 2024-09-04 | **Insight Generator**: summaries every few hundred words, each linked back to its passage; drag insights onto whiteboards (2024-09-25) | changelog 2024 v1.36.0, v1.40.0 |
| 2024-11 | AMA: "an AI tutor that can immediately understand my current level"; "bridge the gap between outside knowledge sources … and your learning and research notes" | [AMA Nov 2024](https://wiki.heptabase.com/ama-2024-11) |
| 2024-12-09 | Podcast import; transcripts and insights for media cards | changelog 2024 v1.48.0 |
| 2025-06-25 | Chat: talk with collaborators, pull messages onto a whiteboard; cards as context | changelog 2025 |
| 2025-07-11 | Whiteboards as context; reference links in answers | changelog 2025 |
| 2025-07-21 | **"Removed the 'Insight' button in the card tab"** | changelog 2025 v1.65.0 |
| 2025-08-04/12 | Selected text, images and PDF cards as context; **MAX mode** for long context; thumbs up/down "to help the Heptabase team improve AI features"; regenerate | changelog 2025 |
| 2025-09-25 | PDF parsing with OCR | changelog 2025 v1.74.0 |
| 2025-09-26 | Essay: *The Best Way to Use AI for Learning* | Medium |
| 2025-11-24 | **Chat with the entire knowledge base** (Space) | changelog 2025 v1.79.1 |
| 2025-12-05 | Research a topic; Premium plan; "Free AI usage for all users" | changelog 2025 v1.81.0 |
| 2025-12-10 | **Heptabase MCP** | changelog 2025 v1.81.2 |
| 2025-12-26 | **AI actions** on whiteboard cards (hover buttons, default or custom); an "All actions" panel (2026-01-07) | changelog 2025 v1.82.0; 2026 v1.82.7 |
| 2026-02-04 | Auto mode for choosing the model | changelog 2026 v1.83.6 |
| 2026-03-05 | Premium+ plan; Premium credits doubled | changelog 2026 v1.84.4 |
| 2026-03-31 | **AI Tutor**; on-demand paid usage | changelog 2026 v1.88.0 |
| 2026-04-20 | **Goal Discovery**: "AI reads across your recent whiteboards and surfaces the learning directions already taking shape in your own thinking" | changelog 2026 v1.90.6 |
| 2026-04-22 | **Heptabase CLI** for coding agents; official CLI skills on GitHub | changelog 2026 v1.91.0, v1.91.3 |
| 2026-05-20/23 | **The agent edits card content and journals**; the tutor edits lesson content "with a diff view for you to review the changes before accepting" | changelog 2026 v1.96.0, v1.96.1 |
| 2026-06-02 | The agent edits tag databases, "with snapshot-based undo like other edits" | changelog 2026 v1.98.0 |
| 2026-07-23 | **Skills via `/`**; **Space Instructions**; chats as tabs; the organize-your-knowledge-base agent | changelog 2026 v1.99.0; video |
| 2026-07-24 | OpenRouter and open models (DeepSeek, Qwen, Kimi, GLM…) | changelog 2026 v1.100.0 |
| 2026-07-27 | "Use ChatGPT Codex inside Heptabase"; the composer shows whether the next message uses a ChatGPT plan, your key or Heptabase credits | changelog 2026 v1.101.1 |
| 2026-08-04 | "AI chat can now use your active view, including selected whiteboard objects and the current PDF page" | changelog 2026 v1.102.0 |
| 2026-08-14 | **Break down book** skill; the skills video | changelog 2026 v1.103.0 |
| 2026-08-18 | Agent and Tutor on mobile | changelog 2026 |
| 2026-09-23 | ChatGPT plugin (search, read, create, edit) | changelog 2026 |
| 2026-10-27 | "Add comments to individual context items" | changelog 2026 v1.114.0 |

### 1.6 Where AI sits in the UI

From [Work with AI](https://wiki.heptabase.com/work-with-ai) unless noted.

- **Chat belongs to a whiteboard.** "Each whiteboard represents a topic you care about … click **Chat** in the upper
  right corner to view chats related to this whiteboard." The same chat holds collaborators and "AI mode". The
  whiteboard plays three roles for chat: "Thinking tool", "Topic-based folder", "Knowledge context".
- **Several ways to start one:**
  - right-click an object → **New Chat**;
  - hover a PDF → **Ask AI**;
  - select text → **Add to Chat**;
  - **+** to add cards or a whole whiteboard;
  - **@** to mention a card, section or whiteboard;
  - the PDF title above the box → a page range;
  - select paragraphs of a parsed PDF → add them.
- **Answers carry citations.** In Research a topic, "AI responses will include citation links to the original
  sources, pointing to specific paragraph blocks or timestamps." **New card** saves an answer as a card.
- **Answers are editable.** "One of my favorite uses is to edit AI's reply messages, highlighting paragraphs I find
  important, adding some of my own annotations, and deleting information that's not useful to me." The **Edit**
  button sits on each reply. Messages can be dragged onto the whiteboard.
- **AI actions:** "Hover over any card on the whiteboard to reveal AI action buttons … default or custom AI
  actions."
- **Journals by date range:** right-click → **Calendar** puts every journal from a range on a whiteboard, then you
  chat with the board. "Ask AI to read them and then ask about things you don't know about yourself."
- **Agent sessions:** the organize video shows a **New session** button and a "Set up my AI agent" entry. Chats
  open as tabs (2026-07-23).
- **The tutor is its own mode** with a pane system: tabs moved to the right sidebar on 2026-06-23, and notes open in
  the pane opposite (changelog 2026).
- **Tutor answers go onto the board too:** "You can now drag AI chat messages onto the whiteboard in AI Tutor mode"
  (2026-04-14).
- **The current view is context:** the agent may know "which card, whiteboard, or PDF page is open and which objects
  are selected" ([Space access](https://support.heptabase.com/en/articles/13009956)).

### 1.7 What the AI may read

From [What Space content can the AI Agent access?](https://support.heptabase.com/en/articles/13009956), 2026-09-28:

- "Space search is on by default. When it is on, the AI Agent can proactively search your current Space."
- It works by search then read: "Space search does not send your entire Space to the model at once. The Agent first
  searches … then reads the content it needs."
- "**Space search controls whether the Agent can proactively search your Space. It is not a master switch for
  whether AI can access Space content.**"
- "Space search does not currently provide per-card or per-whiteboard exclusions. A prompt such as 'Do not read
  this card' is an instruction to the Agent, not a system-enforced access restriction."
- The activity shown in the chat is "not a complete data-access report".

### 1.8 What the AI may change

- **The built-in agent writes directly.** It can:
  - edit card content (2026-05-20) and journals (2026-05-23);
  - create and arrange whiteboards, sections, connections and mind maps (videos; changelog 2026-08-14);
  - edit tag databases, "with snapshot-based undo like other edits" (2026-06-02).
- **What review exists:**
  - "Improve performance when previewing large AI edits in chat" (2026-10-16) implies a preview of edits
    **[INFERENCE: whether it's an accept step or a view after the fact isn't documented]**;
  - the tutor's lesson edits come "with a diff view for you to review the changes before accepting" (2026-05-23);
  - the tutor's syllabus updates come with a diff (2026-04-14).
- **Attribution is one flag per card.** A "Created by AI" filter in the card library (2026-04-08). Notes made through
  the CLI are "marked as Created by AI by default; use `--no-created-by-ai` to opt out" (2026-08-14).
- **External agents:** MCP connections get read-only or read/write tools depending on what you authorize
  ([MCP](https://support.heptabase.com/en/articles/12679581)). The CLI saves with a content hash and refuses
  conflicting writes: "If the content has changed since you read it, the save is rejected with a conflict". It also
  insists: "**DO NOT** ask or allow agents to directly read, write, or modify Heptabase app data through local
  database files" ([CLI](https://support.heptabase.com/en/articles/14715462)).

### 1.9 Skills, instructions, and the agent that organizes

From the [skills video](https://www.youtube.com/watch?v=UDHKmQhPOWw), 2026-08-14, Alan narrating:

- **What a skill is:** "A skill is a predefined workflow or recipe on how to do a task."
- **Making one by talking** (0:40–2:19): you tell the agent you want a skill. It asks for the workflow, then
  proposes "a skill called **map source claims**" with "the input output and the proposal of like how it's going to
  execute". You approve it, or "discuss with AI on how what is the actual skill that you want". Then "the content of
  the skill is in this card": you read it and "adjust it or tell AI to adjust it".
- **Running it** (2:33): "type the slash command … You have the book in the context and then you are typing the
  shortcut of the skill." On a 300-page Hume PDF, it made one mind map per part of the book plus an overview. Each
  claim is a card with "a citation link … when I click the citation, I can actually locate back to the original
  content of the book."
- **Why** (4:02): "before the AI era … we have to like skim through it … But now … we can actually have a really good
  overview … before we dive into the content … you can already have a map in your mind. And then you can kind of
  like verify the content with what you have understand."
- **Editing** (5:13): from the `/` list, ⌘↩ on a skill opens its workflow for editing, and you can change its
  shortcut.
- **One size doesn't fit all** (6:08): "there is no best way to visualize content … everyone process information in
  different way."
- **The built-in Break down book skill** (6:48): a card per two or three pages, in page order, each a summary with
  citations "following by the order of the content inside the book". Officially it "turn[s] a book or chapter into a
  paragraph-complete, citation-backed whiteboard" (changelog 2026-08-14). The
  [long-PDF article](https://support.heptabase.com/en/articles/16762580) says to run it one section at a time ("Stop
  after this section so I can review it"). It "does not bypass context limits".

From the [organize video](https://www.youtube.com/watch?v=BsB7Hr6bFHc), 2026-07-23:

- **The problem:** "organizing these notes and organizing these sources, it takes effort … it is basically a …
  scaling problem … we want our AI agents to take the job of organizing knowledge base from us, so we can focus on
  reading and asking questions."
- **"Set up my AI agent"** reads the space and proposes top-level whiteboards ("projects, topics, and life"). It
  creates them and writes **a card called Instructions**: "the rules, the principles that AI is going to use to
  organize your knowledge base … you can totally customize it."
- **Paste links into a new session.** Each becomes a web or video card, is filed onto a sub-whiteboard it creates,
  and gets a summary. "If there's no correct places, it will create one … it will also refactor it maybe merge some
  whiteboard into a bigger one or split that large whiteboard."
- **Space Instructions:** "set Space Instructions to customize how AI works in your space" (changelog 2026-07-23).

### 1.10 AI Tutor

From [heptabase.com/ai-tutor](https://heptabase.com/ai-tutor) and the changelog:

- "An AI agent that guides you toward your goals through structured, personalized learning sessions."
- "Share your learning goal, and let AI Tutor build a personalized course around your level and materials."
- **A course** has a syllabus of topics and numbered lessons; the demo course is History of Western Philosophy, 16
  topics.
- **A lesson** is planned in the chat ("Start planning the lesson"), then written as a lesson page in parts, with a
  progress count ("0/4 completed") and a Review part.
- **Notes for review:** "Let AI Tutor turn each lesson into organized notes on your whiteboard, so review feels
  effortless" ("Yes, create notes" → "Lesson 1 note").
- It reads your whiteboards and searches your cards (2026-04-17) and can use your sources and existing cards as
  material (2026-04-01/12). A **Premium mode** costs more credits (2026-04-21). Long conversations auto-compact
  (2026-05-08).
- **It runs only on Heptabase credits.** "AI Tutor and Voice Note always use your monthly Heptabase AI credits"
  ([API keys](https://support.heptabase.com/en/articles/10505755)).

### 1.11 Models, privacy, pricing

- **Models:**
  - Pro: "Gemini series" only.
  - Premium and Premium+: "Supported Gemini, OpenAI, and Anthropic models".
  - "New provider models are not automatically available"
    ([pricing](https://support.heptabase.com/en/articles/12990121)).
  - The changelog adds and removes named models every few weeks (for example "Support GPT-6 Sol, GPT-6 Luna, and
    Claude Opus 5.5 models", 2026-09-23).
  - You choose which models appear in the pickers (2026-07-28).

- **Prices** ([pricing](https://support.heptabase.com/en/articles/12990121)):

  | Plan | Monthly | Yearly | AI credits a month |
  |---|---|---|---|
  | Pro (early bird) | $9.99 | $83.88 | 100 |
  | Pro | $11.99 | $107.88 | 100 |
  | Premium | $23.99 | $215.88 | 1,800 |
  | Premium+ | $71.99 | $647.88 | 8,100 |

  - Credits cover "the AI Agent, AI Tutor, video transcripts, Insight generator, and voice notes".
  - Unused credits don't carry over.
  - After the credits run out, **Basic models stay free for reading**: "on-demand charges apply only if the AI Agent
    successfully changes content. Read-only conversations remain free."
  - There is on-demand usage with a monthly cap, bring your own key, and "Sign in with Codex". The 7-day trial
    gives Premium's credits.
- **Bring your own key** ([API keys](https://support.heptabase.com/en/articles/10505755)):
  - OpenAI, Anthropic, Gemini, OpenRouter (`:free` models not supported);
  - any OpenAI-compatible endpoint (Chat Completions or Responses) and Vertex AI, models added by hand, "must support
    the streaming and tool use required".
  - Custom providers work only in AI Chat, not in the Tutor, voice notes or transcription.
- **The data stance** ([Is my data safe?](https://support.heptabase.com/en/articles/10448141), 2026-09-22):
  - Data is stored on AWS us-west-1, encrypted in transit and at rest, "different from end-to-end encryption.
    Cloud features such as search and AI need to process readable content on servers".
  - "Turbopuffer is used for AI semantic/hybrid search. The AI search index includes content chunks and metadata …
    as well as vector representations."
  - "Using your own API key … does not make the workflow local-only or bypass all Heptabase server processing."
  - "**This article does not make a blanket promise of zero retention, no training, or one processing region across
    all providers.**"
- **What they said in 2024.** From the [August 2024 AMA](https://wiki.heptabase.com/ama-2024-08): "you should be
  able to decide what data you want to send to those AI models based on your level of trust in companies like
  OpenAI, Anthropic, and Google, who all claim they will not store your data or use it to train models."

---

## 2. Why: their stated reasons

### 2.1 Reading

- **Acquisition, retention, application** over storage (§1.1). The method exists so that "the thought process you
  invest" happens. The one-sentence title is a retrieval cue for months later.
- **Concepts, not books, are the unit of connection.** That's why the literature card is dissected (§1.1).
- **No perfect structure up front.** Structure grows per project (§1.2).

### 2.2 AI

- **AI should make harder learning possible, not old learning faster.** From the
  [essay](https://medium.com/heptabase/the-best-way-to-use-ai-for-learning-762c3467bdf1): "the most important
  question to ask is not 'how to learn more efficiently,' but 'how to become capable of learning knowledge that is
  more com[plex]'." On the choice between more easy material and the best textbook: "the first path leads to
  diminishing returns … engaging with primary sources is more valuable than ever."
- **Explicit context beats retrieval.** "Without parsing, most AI models don't actually read the entire PDF as
  context … (usually based on RAG) is far from perfect. By parsing the PDF, you gain control over which parts the AI
  must use as context."
- **Make reading material that suits the learner.** Translate keeping terms in English; summaries as a "compass"
  before history chapters; for maths, "a list of key definitions, each with an intuitive explanation, along with a
  set of guiding questions," because summaries don't help there.
- **The whiteboard is a desk, not a diagram.** "The true nature of a whiteboard is that it's a giant, borderless
  desk … The size of your desk determines how much information you can see at once." Seconds versus milliseconds to
  look back "can have such a big impact on focus".
- **Context is already there when you ask.** "Whenever I get stuck and want to ask the AI a question, it already has
  all the context." His examples: explain, give a concrete example, check my understanding, "have it quiz me", read
  ahead in the PDF. "It feels like carrying around a professor who has already read the entire book." Dragged
  answers stay on the board, so tomorrow "I can instantly get back into the flow."
- **Notes stay in your own words.** Step 4 is a blank note in the side panel where he copies, edits and reshapes
  material into nested bullets. Step 5 is the 2023 dissection.
- **Learning can't be outsourced.** "Learning is one of those domains where 'outsourcing' is meaningless. Having AI
  solves 100 math problems for you won't make you better at math. But having AI gives you hints when you're stuck."
  On choosing a book: "If you need AI for every single sentence, the book is probably too advanced."
- **2024 priorities.** From the [August 2024 AMA](https://wiki.heptabase.com/ama-2024-08):
  - first, "Using AI to help you extract insights from lengthy knowledge sources 10x faster";
  - second, "an AI professor with deep domain knowledge to work with you on a whiteboard";
  - transcription, grammar, search and Q&A over the knowledge base are "low-hanging fruit … their priority will not
    be higher than the ones that actually give our users a better capability to deal with complexity."

  Asking your knowledge base later shipped anyway, on by default (§1.7).
- **Less organizing, more thinking.** From the [November 2024 AMA](https://wiki.heptabase.com/ama-2024-11): "how can
  we let users spend more time on the 'flow of thinking and learning' and less time on 'figuring out how to write and
  organize notes?'" The 2026 organize video is that answer taken to its end: the agent does the filing (§1.9).
- **Skills, because people differ.** "There is no best way to visualize content" (§1.9). A skill can be reused on
  any later source.

---

## 3. Lessons for pile

pile's frame, for reference:
- **One surface:** day pages, notes, skills and archived articles in one editor (`docs/PLAN-roadmap.md:15-17`).
- **The agent extends pile:** for example, "archive these links and keep a reading board" (`docs/PLAN-roadmap.md:18-21`).
- **Threads:** anchored conversations whose note is the conversation (`docs/PLAN-threads.md:21-38`).
- **A read-only agent:** pinned to zero retention, writing only its answers and `agent/feedback.md`
  (`docs/PLAN-roadmap.md:78`; `docs/PLAN-v0-ask.md:12-15,76-90`).
- **Stems:** a note grows off its day with one gesture and never a filing decision (`docs/PLAN-stems.md:19-22`).

| # | Heptabase idea | Verdict |
|---|---|---|
| L1 | Dissect a literature note into concept notes, leaving links | **Adapt: build stem-a-selection (S3)** |
| L2 | One-sentence titles | **Adapt** as a link-text convention, not file names |
| L3 | Citations that jump to the exact passage | **Adopt**, on thread anchors |
| L4 | Highlights as objects, gathered and located back | **Adapt** as a query over `==…==`, not cards |
| L5 | Web clipper with offline snapshot | **Adapt** as a Markdown file in `reading/` |
| L6 | Readwise, Kindle, Zotero sync | **Adapt** one-way import; **avoid** two-way sync |
| L7 | YouTube and podcast transcripts | **Adapt later**, as Markdown with timestamp links |
| L8 | PDF annotation and parsing | **Avoid** a PDF reader; **adapt** PDF → Markdown as a skill |
| L9 | Explicit, bounded context over RAG | **Already have**; extend with ranges |
| L10 | AI started on the object or selection | **Already have** (threads) |
| L11 | Edit the AI's answer, then drag it into your notes | **Already have** the editing; **adopt** "answer → stem" |
| L12 | Skills made by talking, `/` to run, reading skills built in | **Adopt** |
| L13 | Space Instructions | **Already have** (`agent/SOUL.md`) |
| L14 | The agent that files and refactors your knowledge base | **Avoid**; adapt as proposals |
| L15 | Journals over a date range as AI context | **Adapt** as a thread over days |
| L16 | AI Tutor (courses, lessons, notes) | **Adapt later, small**; open question |
| L17 | Space search by default; no enforced exclusions | **Avoid**; **adopt** the candid access page |
| L18 | Server-side vector index; no ZDR promise | **Avoid**; pile's stance is the differentiator |
| L19 | Direct agent edits with snapshot undo; diff only in the tutor | **Already planned** (proposals); keep it |
| L20 | "Created by AI" flag | **Already have**, finer (per-line edit log) |
| L21 | Credits, plan-gated models, billing source in the composer | **Avoid** credits; **adopt** the billing line |
| L22 | MCP, CLI and plugin with hash-checked saves | **Adopt** the hash check for pile's inbound door |
| L23 | Many separate AI entry points | **Avoid** |
| L24 | Thumbs up/down sent to the vendor | **Already have**, better (`agent/feedback.md`) |

### L1. Dissecting a source into concepts: build stem-a-selection

- **Heptabase:** select blocks in the book card, drag them out to a new card. The book card ends as links to its
  concepts (§1.1).
- **pile:** this is S3 exactly, as pile already specifies it. "Stemming a selection moves the lines into the new
  note and leaves a link where they were" (`docs/PLAN-stems.md:14-15`), with `Space n` / ⌥⌘N, a crash order that
  never loses lines, and undo (`docs/PLAN-stems.md:95-107`). It is "on hold" (`docs/PLAN-stems.md:7`).
- **Adapt:**
  - Un-hold S3 and treat a reading note (a clipped article, a Readwise import) as the main case, not only the day
    page.
  - Afterwards the source note reads as a list of links to its concepts, as in Heptabase's "re-paste the links"
    step, at no extra cost.
  - Concept notes made from a source are stems of the source (`reading/mindstorms.engineers-subculture.md`), so the
    title bar shows where each came from (`docs/PLAN-stems.md:111-114`).
- **Changes:** `PLAN-stems.md` S3 priority; roadmap bucket 7 ("stemming a selection", `docs/PLAN-roadmap.md:147-148`).

### L2. One-sentence titles

- **Heptabase:** the concept's claim in one sentence as its title, so a list of links reads as the book's argument.
- **pile:** names are file names (`docs/PLAN-stems.md:40-53`). A sentence makes a poor file name, and asking for one
  is the "filing decision" stems avoid (`docs/PLAN-stems.md:19-22`).
- **Adapt:**
  - Keep the file name short. Make the **link text** the sentence: pile writes standard Markdown links whose text is
    free (`docs/PLAN-stems.md:16-17`).
  - When stemming, offer the stem's first line as the link text when it reads as a sentence.
  - [INFERENCE] A thread on the stem can suggest the sentence ("say this in one sentence"). You type it; the agent
    doesn't write it into your page (`docs/PLAN-threads.md:13`).
- **Open question 2.**

### L3. Citations to the exact passage: adopt, on thread anchors

- **Heptabase:** insights, chat answers, skill output and tutor lessons all cite paragraphs, PDF pages or timestamps
  you can click (§1.6, §1.9). That's what makes AI summaries something you can check.
- **pile has the mechanism.** A thread is found again by "the quoted text and a little context either side … where
  it was if its text is still there, else the nearest place" (`docs/PLAN-threads.md:43-47`).
- **Adopt:**
  - When the agent quotes from a note, the answer carries a link to the file plus the quote.
  - pile resolves it the way it resolves a thread anchor, opening the file with that text selected.
  - The text stays plain Markdown (a link, and the quote in `>`) and degrades to "the file" in other apps.
- **Changes:** `PLAN-threads.md` "Later" (a citation format); the agent's system prompt. This is also the
  foundation for L4, L7 and L12.

### L4. Highlights you can gather and trace back: adapt as a query

- **Heptabase:** each highlight is its own object (§1.4).
- **pile:**
  - `==text==` highlights are drawn, in nine colours (`crates/pile-editor/src/style.rs:83,157`), with ⇧⌘H
    (`crates/pile-editor/src/keymap.rs:26`).
  - Sahil's vault has 70 files using them (`docs/research/notes-corpus.md:28`).
  - The roadmap already plans "Facts with sources: queries over notes (tasks, highlights, headings, frontmatter)"
    (`docs/PLAN-roadmap.md:34`).
- **Adapt, without new objects:** a query block or view listing every `==highlight==` in a folder or source, each
  linking back by L3's quote anchor. It's computed, never written (`docs/research/extensibility.md:84`, L4a).
  Highlights then become material for threads ("what connects my highlights in these three articles?") without a
  card type.
- **Avoid** making highlights separate files. The text would live in two places, and a highlight would stop being
  ordinary Markdown that other apps read (`==…==` is Obsidian's and Typora's syntax, `docs/research/notes-corpus.md:246`).
- **Watch out:** Heptabase still can't filter highlights by source in its panel (§1.4), a reminder to put the
  source in the query result.

### L5. Web clipping and read-it-later: adapt as a Markdown file

- **Heptabase:** a Chrome clipper, web cards with a full offline snapshot, and the mobile share sheet (§1.3). The
  founder had a board called "Hepta as a Browser: Web Annotation & Read it later" (§1.2).
- **pile:**
  - The roadmap lists "Archiving articles with their discussions; a reading board" as something people build with
    the agent (`docs/PLAN-roadmap.md:34`).
  - The reading board is designed as a view over `reading/*.md` with frontmatter `url` and `read`
    (`docs/research/extensibility.md:150-151`).
  - The capture research recommends a Chrome extension with native messaging (Tier 1), carrying "selection
    text/HTML→markdown, URL, title, og:image, user-chosen page-content" (`docs/research/quick-capture.md:122`), and
    treating captured content as untrusted (`:135`).
  - Sahil's Obsidian web clippings already use `title, source, author, published, created, description, tags`
    frontmatter (`docs/research/notes-corpus.md:34`).
- **Adapt:**
  - A clip is `reading/<slug>.md`: that frontmatter, the readable article as Markdown, and images saved locally in
    `assets/`. That is the offline snapshot, in a format that opens anywhere.
  - Read it in pile's editor, highlight with `==`, start threads on passages, stem concepts out (L1).
  - Link the clip from today's page, so the day stays the spine.
- **Avoid** having the agent fetch pages itself by default. The agent's network is off unless granted
  (`docs/PLAN-roadmap.md:269`). The fetch belongs to the clipper or the share sheet: the user's own action.
- **Changes:** `docs/research/quick-capture.md` Tier 1 (gains a "save the whole article" mode); roadmap "Capture from
  other apps" (`docs/PLAN-roadmap.md:286`).

### L6. Readwise, Kindle, Zotero

- **Heptabase:** live two-way-ish Readwise sync, and the support page documents "edited highlights or notes reverted
  to earlier content". Zotero sync is beta.
- **pile:** Sahil's vault has `Literature/` with 755 Readwise imports via `readwise-official`
  (`docs/research/notes-corpus.md:15-16`). The import plan lets him leave that folder out
  (`docs/research/import-obsidian.md:39,440`).
- **Adapt:** a skill that pulls Readwise's export **one way** into `reading/<book>.md`, appending new highlights and
  never rewriting text you edited. Heptabase's own Step 1 is "export all the highlights of the book into a Markdown
  file", and that is all pile needs.
- **Avoid** a background sync that writes into notes you edit. It is the bug Heptabase shipped a fix for on
  2026-10-27, and it would break "one writer per file".
- [INFERENCE] With the sandbox, this is a user skill plus a host grant for `readwise.io`, not a pile feature
  (`docs/PLAN-roadmap.md:258,269`).

### L7. Video and podcast transcripts: adapt later

- **Heptabase:** a transcript, not the raw media, is the context. Lines jump to timestamps. Podcasts are transcribed
  by AI on credits (§1.3).
- **Adapt (later):** a skill writes `reading/<talk>.md` with frontmatter `url` and paragraphs that start
  `[12:34](https://youtu.be/ID?t=754)`. L3 citations then land on a timestamp link for free.
  - Fetching captions needs the network grant.
  - Transcribing audio needs a model. A local `whisper` in the sandbox keeps "Local and private"
    (`docs/PLAN-roadmap.md:57`).
- No priority before sync. It's on the list because Heptabase shows the same Markdown-plus-citations approach covers
  media.

### L8. PDFs: avoid a reader, adapt conversion

- **Heptabase:** a PDF reader with highlights, area highlights and OCR parsing.
- **pile:** "No separate reading view or preview. Everything is read where it's written"
  (`docs/PLAN-editor.md:967-968`). PDF annotation is among the things "most of which are separate apps"
  (`docs/research/extensibility.md:85`).
- **Avoid** building a PDF reader.
- **Adapt:** a skill that converts a PDF (or a page range) to Markdown under `reading/`, keeping page markers as
  headings (`## p. 32`). Then it's readable and highlightable in pile, and L3 can cite pages. Alan's case for parsing
  (control over context instead of RAG, §2.2) is the case for this conversion.
- [INFERENCE] Converters like `marker` already appear in Sahil's skill corpus
  (`docs/research/editor-core/e6/highlight-eval/shell.jsonl:37`). This waits on running skill scripts, which aren't
  in v0 (`docs/PLAN-v0-agent-platform.md:245-248`).

### L9. Explicit, bounded context: already have; extend with ranges

- **Heptabase:** page ranges, "Stop after this section", MAX mode, and an argument against RAG (§1.11, §2.2).
- **pile:**
  - A thread sends the note as it is plus the quote (`docs/PLAN-threads.md:30-32`).
  - The agent reads files itself with ranged `read_file` and `search` (`docs/PLAN-v0-ask.md:62-64`).
  - There is no vector index.
- **Extend:** when ⌘L starts a thread in a long reading note, attach the section under the caret (heading to
  heading) rather than the whole file. That matches the open question "attach the whole page … or just the paragraph
  under the caret?" (`docs/PLAN-v0-ask.md:197`).

### L10. AI started on the object: already have

- **Heptabase:** right-click → New Chat, select → Add to Chat, @, + (§1.6).
- **pile:** ⌘L on a selection or the caret's spot makes a thread on that text, marked in amber, listed in the
  Threads tab (`docs/PLAN-threads.md:103-125`). "No modes" (`docs/PLAN-threads.md:36`).
- Heptabase's chat-per-whiteboard is the topic container. pile's equivalent is the day or note the thread sits on,
  and threads are notes listed under their day (`docs/PLAN-threads.md:28-29`).
- **Worth taking:** "Add to chat" for a *second* selection into an open thread. Heptabase lets you add several
  context items, and since 2026-10-27, "comments to individual context items". pile's queued comments
  (`docs/PLAN-threads.md:39,153`) are the same idea from the other direction.

### L11. Edit the answer, then take it into your notes: adopt "answer → stem"

- **Heptabase:** you edit the AI's reply to keep what matters, then drag it onto the board or click **New card**
  (§1.6). Alan's step 4 then rewrites it in his own words (§2.2).
- **pile has the first half.** The thread note is ordinary text you edit; your edits are marked as yours and the
  agent sees them (`docs/PLAN-threads.md:30-32,79`).
- **Adopt the second half:** select part of a thread note and stem it (L1's gesture) into a new note or onto
  today's page. The link back to the thread is kept, so the provenance stays.
  - This is the roadmap's "putting an answer into the page" (`docs/PLAN-roadmap.md:136`).
  - It is your gesture, not an agent write, so "one writer per file" holds.
  - Lines arriving in your note keep their agent attribution from the edit log, so the author bars still say who
    wrote them [INFERENCE: needs the log to carry provenance across a move; check S3's design].

### L12. Skills: adopt, with two reading skills built in

- **Heptabase:**
  - You describe a workflow, the agent proposes a skill (input, output, steps), you approve, and it's saved as a
    card you can read and edit.
  - `/` runs it on whatever is in context; ⌘↩ on it opens it for editing.
  - Built-in: *Break down book*. Shown: *Map source claims*.
- **pile:**
  - Skills are `SKILL.md` folders in `~/Pile/agent/skills/` and `~/.agents/skills/`
    (`docs/PLAN-v0-agent-platform.md:75-80`), read with `read_skill` (`docs/PLAN-v0-ask.md:65`).
  - "Skills you invoke with `/`" are not in v0 (`docs/PLAN-v0-ask.md:171`).
  - "The agent learning: skills and memory as proposals you approve" is item 3 of the threads' later list
    (`docs/PLAN-threads.md:154-155`).
  - A built-in `pile` skill for help is planned (`docs/PLAN-roadmap.md:126-127`).
- **Adopt:**
  1. **Writing a skill by talking, as a proposal.** In a thread, "make this a skill". The agent proposes a
     `SKILL.md` as a diff you accept, and it lands as a file you can open in pile like any page. Heptabase saves its
     skills as cards, and pile's skill-as-file is the same idea, more portable.
  2. **`/` in a thread note** lists skills (Delta does this too, `docs/research/delta.md:65`).
  3. **Two reading skills shipped in `~/Pile/agent/skills/`:**
     - **break-down**: a source (or one section) becomes a stem of the source with one section per part, each
       summary citing its passage (L3), stopping after one section for review as Heptabase advises;
     - **map-claims**: the source's claims as a nested list, each claim one sentence (L2) with a citation.

     Both write only into a note the agent owns, a stem it creates, until proposals exist
     (`docs/PLAN-threads.md:36-38`).
  4. **A learner-profile line in `SOUL.md`**, Alan's "translate but keep terms in English" and "for maths:
     definitions plus guiding questions" (§2.2). That's a convention, not code.

### L13. Space Instructions: already have

- **Heptabase:** an Instructions card written at setup; Space Instructions (§1.9).
- **pile:** the agent's character from `agent/SOUL.md` (`docs/PLAN-roadmap.md:78`), sent with every request
  (`docs/PLAN-v0-ask.md:184`).
- **Worth taking:** Heptabase *writes the first version for you* after reading the space ("Set up my AI agent").
  pile could offer the same in onboarding: the agent reads a sample of day pages and proposes a `SOUL.md` as a diff.

### L14. The agent that files everything: avoid; adapt as proposals

- **Heptabase:** the agent creates whiteboards, files every new source and note, and refactors (§1.9). It answers
  "organizing … is a scaling problem".
- **pile's premise is the opposite.** Every tool "that asked for a name, a place or a type while you write" slowed
  writing, and "nothing must depend on keeping a graph by hand" (`docs/PLAN-stems.md:19-22`). The day page absorbs
  everything, so there's nothing to file. Letting an agent move notes would also break "one writer per file" and
  "bytes you didn't touch never change" (`docs/PLAN-roadmap.md:17`).
- **Adapt the part that helps:** a weekly or on-demand skill that *proposes* connections, such as "these five day
  entries mention the hackathon; stem them into `notes/Bio-Hackathon.md`?" or a missing link. It comes as one diff
  you accept or reject (`docs/PLAN-threads.md:151-152`). Renames already follow the proposal model
  (`docs/PLAN-stems.md:138`).

### L15. Journals over a date range as context: adapt

- **Heptabase:** right-click → Calendar puts a date range of journals on a board, then you chat with it (§1.6).
- **pile:** "Weekly and monthly reviews over the day pages" are listed as something people build
  (`docs/PLAN-roadmap.md:33`); the agent can already `list` and `read_file` `days/` (`docs/PLAN-v0-ask.md:62-63`).
- **Adapt:** a thread started from the Days view on a selected range of days, or a `/review` skill that takes a
  range, sends those day pages explicitly (L9), and cites back into them (L3). It's the first skill most journal
  users will want.

### L16. AI Tutor: adapt later, small (open question)

- **Heptabase:** a goal becomes a syllabus, then lessons in parts, progress, review, and lesson notes on the board
  (§1.10). It's credits-only and Heptabase's newest headline feature (the home page leads with "Master anything you
  learn").
- [INFERENCE] **In pile's model:**
  - a course is a note the agent owns (`notes/Western Philosophy.md`, the syllabus);
  - each lesson is a stem of it, written by the agent;
  - your own notes are stems you write;
  - a lesson waiting for you shows on today's page through a view section (`docs/research/extensibility.md:84`,
    L4b).

  No new machinery beyond skills, agent-owned notes and views.
- Not now: it depends on agent writes (proposals or owned stems) and views, neither built. **Open question 3.**

### L17. Access: avoid the default; adopt the candour

- **Heptabase:** Space search on by default; turning it off "is not a master switch"; no per-card exclusions; a
  prompt is "not a system-enforced access restriction" (§1.7).
- **pile:**
  - The agent's scope is `~/Pile/**`.
  - A deny list (`.env*`, `*.pem`, `*.key`, `id_*`, `.pile/`) "beats scope", enforced in the tool host
    (`docs/PLAN-v0-ask.md:62-69`).
  - The roadmap wants secret-file rules checked "before a thread is sent, not only in tools"
    (`docs/PLAN-roadmap.md:129-132`).
- **Adopt:**
  1. A help page or `pile` skill section titled like Heptabase's ("What can the agent read?"), saying which limits
     are enforced (scope, deny list, network off) and which are only instructions.
  2. **Per-note or per-folder exclusion that is enforced:** for example a frontmatter flag or an
     `agent/ignore` file the tool host honours, tested like the read-only test (`docs/PLAN-v0-ask.md:161-164`).
     Heptabase users can't get this. **Open question 4.**

### L18. Server-side index and no zero-retention promise: avoid

- **Heptabase:** content chunks and vectors on Turbopuffer; AWS; "no blanket promise of zero retention, no
  training"; bring-your-own-key "does not make the workflow local-only" (§1.11). In 2024 they leaned on providers'
  "claims" (§1.11).
- **pile:**
  - OpenRouter requests carry `provider: {zdr: true, data_collection: "deny"}` and pile "never falls back to a
    non-ZDR route" (`docs/PLAN-v0-ask.md:124,135`).
  - Settings tells you, as you type a model id, whether a zero-retention provider with tools runs it
    (`crates/pile/src/settings_page.rs:2310-2331`).
  - "No account, no telemetry" (`docs/PLAN-roadmap.md:56-57`).
- **Already have**, and it's the clearest contrast with Heptabase for anyone who reads their data page.
  [INFERENCE] Worth one line in pile's positioning: your notes are never indexed on a server, and every model request
  is zero-retention or local.

### L19. What the agent may change: already planned; keep the order

- **Heptabase:** the agent edits cards, journals, databases and layouts directly, with snapshot undo. Diffs before
  accepting appear only in the tutor (§1.8).
- **pile:**
  - The agent writes only into its own thread note (`docs/PLAN-threads.md:13`).
  - Results reach your notes "as diffs you choose from" (`docs/PLAN-threads.md:38`).
  - Every edit is undoable, logged and attributed (`docs/PLAN-roadmap.md:22-26,257`).
- **Keep it.** Heptabase reached diff-before-accept for the tutor's lessons, not for your own cards. That ordering is
  backwards for a journal: your own words deserve the stronger review.

### L20. "Created by AI": already have, finer

- **Heptabase:** one flag per card, plus a filter (§1.8).
- **pile:** per-line authorship from the edit log, shown as bars (`docs/PLAN-threads.md:64-66,123`).
- **Worth taking:** a filter in the picker or a query ("notes the agent wrote") is cheap once agent-owned notes
  exist.

### L21. Pricing AI: avoid credits; adopt the billing line

- **Heptabase:**
  - Credits per plan, with models gated by plan (Gemini on Pro).
  - "Read-only conversations remain free" on Basic models.
  - The composer shows "whether your next message will use your ChatGPT plan, your own API key, or Heptabase AI
    credits".
  - The Tutor works only on their credits (§1.11).
- **pile:**
  - Bring your own OpenRouter key (`docs/PLAN-roadmap.md:121`).
  - Income from hosted sync and paid setup, with the app free (`docs/research/sync-offering.md:89-91`).
  - "Sign in with ChatGPT" was researched as allowed for open-source apps, provided pile doesn't charge for it
    (`docs/research/agent-subscriptions.md:432`). Heptabase shipped the same thing on 2026-07-27.
- **Avoid** credits and plan-gated models: they would force an account and a server pile doesn't have.
- **Adopt** the composer line. A thread card's footer says which model and which promise ("OpenRouter · zero
  retention", "this Mac") before ⌘↩. The Ask panel had "model chip with the endpoint's promise"
  (`docs/PLAN-v0-ask.md:180`); threads should keep it [INFERENCE: I didn't find it in the thread card; check
  `crates/pile/src/pad/thread.rs`].

### L22. Letting other agents in: adopt the hash-checked save

- **Heptabase:**
  - MCP with read-only or read/write grants (2025-12-10).
  - A CLI for coding agents, whose saves fail if the content changed since it was read.
  - CLI writes marked as AI by default.
  - A ChatGPT plugin (§1.8).
- **pile:** the inbound door, "should other agents and tools write into pile through an MCP server and CLI that go
  through the editor and log?" (`docs/research/extensibility.md:112-113,172-173`).
- **Adopt, when that door is built:**
  - a read/write grant per client;
  - append as the easy path (Heptabase's `journal append` takes Markdown);
  - a full replace only with the hash of what was read;
  - every write logged with that client as its author.

  Their warning against agents touching the database directly matches pile's rule that writes go through the editor
  and log.

### L23. Many AI doors: avoid

- **Heptabase's surfaces so far:** Insight, Chat, Research a topic, AI actions, Agent sessions, Tutor mode, Goal
  Discovery, MCP, CLI and the plugin, over two years.
- They added the Insight button in 2024 and removed it in July 2025 (§1.5).
- [INFERENCE] Some of this is tutor-versus-agent product splitting for pricing; some is sprawl.
- pile's "one way in" (`docs/PLAN-threads.md:36`) plus skills under `/` covers what Heptabase built as separate
  features: an insight is a break-down skill, an AI action is a skill on a selection, research-a-topic is a thread
  plus clipped sources.
- **Keep one door.**

### L24. Feedback: already have, better

- **Heptabase:** thumbs up/down "to help the Heptabase team improve AI features" (2025-08-12).
- **pile:** `note_feedback` appends to a file you own, which a coding agent can read as a to-do list
  (`docs/PLAN-v0-ask.md:76-90`), and it already reorders pile's backlog (`docs/PLAN-roadmap.md:91-93`).
- **Already have.**

---

## 4. Open questions for Sahil

1. **Is stem-a-selection (S3) next for the agent and reading work, after sync?** Heptabase's whole method rests on
   it (L1), and L11 (answer → note) reuses the same gesture.
2. **Sentence-titled links (L2):** should stemming suggest the link text as a one-sentence claim, or stay with the
   name you typed?
3. **A tutor at all (L16)?** Heptabase bets its headline on it. In pile it would be agent-owned stems plus a view
   section on the day page. Want it on the list, or out of scope for a journal?
4. **An enforced "agent can't read this" (L17):** a frontmatter flag, an ignore file, or both? It's the one place
   pile can offer what Heptabase explicitly can't.
5. **Where clips live (L5):** `reading/` beside `days/` and `notes/`, or as stems of the day they were saved on
   (`days/2026-10-28.mindstorms.md`)? The first makes a reading board easy; the second keeps the day as the spine.
6. **Readwise (L6):** bring `Literature/` (755 notes) into pile through the one-way skill, or leave it out as the
   import plan suggests (`docs/research/import-obsidian.md:440`)?
