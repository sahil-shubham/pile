# Onboarding: what a stranger meets in pile, and how to find what the builder can't see

Research for a discussion with Sahil, 2026-10-26. No product code or PLAN changes. Repo citations are `file:line` at
`57522d5` (the files are changing, so a line can move). Outside facts were checked on 2026-10-26 and link to their
source; `[INFERENCE]` marks what I concluded but didn't observe, `[UNVERIFIED]` what I couldn't confirm. Vim has its
own note, [`research/teaching-vim.md`](teaching-vim.md) (how much pile leans on it, the learning curve, teaching it
in place); this one covers the first run as a whole and only counts what is Vim-only.

> "Being comfortable with modal editing / hjkl as navigation makes it very smooth to use, but how much of a
> learning curve is it? How can we plan to teach these the same way we can for Markdown?" … "a lot of
> shortcomings don't show up because I am the builder."

The model to match is how the page already teaches Markdown: what you type stays visible until it's complete, a
heading's `#`s show on the caret's line, and ← steps into a list or quote marker and shows it as editable source
(`research/editor-core/writing-feel.md:239-299`, W1–W10). The writer learns by writing, with nothing to open first.

## Summary

| Question | Answer |
|---|---|
| What does a stranger meet? | A dark, empty page with a date at the top and a caret ([first-launch.png](onboarding/first-launch.png)). Nothing says what pile is, that the page saves itself, that it lives in `~/Pile/days/`, or how to reach anything else. There is no control on the page; everything past typing is behind a key or a menu. |
| What works for them | Typing Markdown (it teaches itself, W1–W10); ⌘P with dates and first lines, and "New note" for a name that isn't there; the right-click menu; Focus and Typewriter Mode explaining themselves once; the thread card's own hints; Help's search box finding a menu item by name ("ask" finds Ask About Selection). |
| Where they get stuck, in order met | ⌘F does nothing (no find bar; only Vim's `/`). ⌘B, ⌘1–6, ⌘K, tables and task keys work but are in no menu and not in Help → Keyboard Shortcuts, so Help's search for "bold" or "heading" finds nothing. ⌘L, then ⌘↩, asks for an OpenRouter key and nothing else (the README promises a model on this Mac), and that setup card can't be closed with Esc and keeps coming back over the page. Sync means a Cloudflare account with R2 turned on (a card) or S3 credentials. The iPhone app and the Mac app are installed by scripts with Xcode. The pile's folder can only be chosen with `PILE_DIR`. |
| How much is keyboard-only | Of what pile can do from the page, **22 editor commands have a key and nothing else** (no menu, no button, not listed in Keyboard Shortcuts), and 7 more of Typora's keys are taken by pile for something else. The menu bar has 46 items (31 with a key). The first screen has 0 controls. §2. |
| How much leans on Vim | Little: Vim is off, and every Space key has a ⌘ twin. Two things are Vim-only, find in the page and following a link from the keyboard (`teaching-vim.md` §2). What leans on the builder is elsewhere: scripts, Xcode, env vars, `settings.json`, the README as the only manual. |
| What other apps do | Logseq writes a 3-minute tutorial into today's journal; Obsidian makes `Welcome.md` and keeps a sandbox vault; Typora opens a Welcome window and ships Quick Start and Markdown Reference as real documents; Zed's first page has a Vim switch and its welcome page shows each action's key; Linear added right-click menus to teach its keys; Superhuman found checklists, tooltips and timed nudges "yielded zero impact". §4. |
| Recommendation | (1) Fix the dead ends a stranger hits in ten minutes: ⌘F, the setup card, a Format menu so every key is in a menu and in Keyboard Shortcuts, and saying where the pile is. (2) A welcome page written in pile, opened on the first launch of a new pile, that teaches by doing, plus a quiet hint on an empty day page. (3) To see what you can't: a cognitive walkthrough with one outsider, five recorded first-use sessions, counts the edit log already holds, and an AI "novice" run as a pre-filter, never as evidence. §7. |

## 1. The walk

### 1.1 How it ran

- **Build and pile.** `target/release/pile` built from `57522d5` (01:45, after the 01:41 commit), started with no path
  argument, `PILE_DIR=/tmp/fresh/pile` (new, empty), `PILE_SYNC_ACCOUNT=headful-scratch` and `HOME=/tmp/fresh/home`, as
  `crates/pile/examples/session_replay.rs:377-382` does. Default settings: no `.pile/settings.json`, so Vim off
  (`crates/pile/src/settings.rs:78`). The Mac was in dark appearance; the window opened at 945×1021.
- **Driving.** Sahil was at the Mac the whole time (`HIDIdleTime` near 0 s, Firefox in front). A throwaway driver in
  `/tmp/fresh` (since deleted) sent a key only while the scratch pile's window was the frontmost window, ran a batch
  only after 90 s without input, held `/tmp/drive/screen.lock` for the batch, and gave focus back to the window that
  had it. The menu bar here is auto-hidden; one click aimed at it landed in another app's window, so the driver then
  refused any point not on the scratch window (a lesson for §6.2). In-window states that need no OS chrome (the
  picker, the sidebar, ⌘N, the mock in §7.1) were rendered headless with `crates/pile/examples/snapshot.rs` at
  `57522d5`, which never takes focus; those images are marked *headless*.
- **What I didn't do.** No agent key was entered: the key is kept in the login keychain under the OpenRouter URL,
  the same item for every pile on the Mac (`crates/pile/src/agent.rs:133`, `:184`), so a scratch pile's setup would
  replace Sahil's. No sync sign-in (it opens the browser on Cloudflare). No clipboard writes (images were added by
  their Markdown). The iPhone wasn't driven (the simulator was running someone's pile); its part below is read from
  the code and the README.

### 1.2 Screen by screen

| # | A newcomer tries | What happens | Where they stop, what's invisible, what assumes the builder | Evidence |
|---|---|---|---|---|
| 0 | Getting pile | `scripts/bundle.sh --install` with Rust 1.98+ and Xcode 27; the iPhone with `scripts/ios.sh device` and Xcode signing | No signed release or TestFlight yet (`docs/PLAN-roadmap.md:153-156`). Everything below assumes someone got past this. | `README.md:12-29` |
| 1 | Opening it | Today's page, empty, caret blinking, "Monday, 26 October 2026" in the title bar. pile has made `days/`, `agent/skills/` and `.pile/` in the folder | Nothing says what pile is, that there's no Save, or where the page is. The folder is `~/Pile` unless `PILE_DIR` says otherwise; there's no way to choose it in the app (Journal Folder… is planned). The pile menu has no About item. | [first-launch.png](onboarding/first-launch.png); `crates/pile-core/src/pile.rs:25-32`, `:93-98`; `docs/PLAN-roadmap.md:195-196`; `crates/pile/src/lib.rs:450-459` |
| 2 | Writing, with some Markdown | `# A heading`, `- item`, `**bold**`, `[link](…)` all render as typed; Enter continues the list; after a pause the caret's line says "You, just now" | Works, and teaches itself (W1–W10). `[ ] a task?` stays text until it's `- [ ] `. The line's age is unexplained (it reads like a collaborator's mark). | [typing-and-cmd-f.png](onboarding/typing-and-cmd-f.png) |
| 3 | Formatting the way other Mac apps do | Select a word, ⌘B: bold. ⌘2: a heading | Works, but nothing shows these keys exist: no Format menu, no toolbar, and Help → Keyboard Shortcuts doesn't list them. Help's search for "bold" or "heading" finds only Apple's help pages. | [menus.png](onboarding/menus.png), [keyboard-shortcuts.png](onboarding/keyboard-shortcuts.png), [help-search.png](onboarding/help-search.png); `crates/pile-editor/src/keymap.rs:324-352`; `crates/pile/src/shortcuts.rs:123-130` |
| 4 | ⌘F to find a word | Nothing, no sound, no bar | The find bar is planned (E7). Only Vim's `/` finds in the page; ⌘⇧F searches every page. | [typing-and-cmd-f.png](onboarding/typing-and-cmd-f.png); `teaching-vim.md` §2 |
| 5 | Getting to other pages | ⌘P lists pages as "Mon 26 Oct 2026 · first line"; a name that isn't there offers "New note “ideas”"; ⌘N asks "Name the new note…". ⌘⇧L shows Files · Outline · Threads | Fine once ⌘P is known: it is in Go → Open a File…. The sidebar has no button (`research/ui-placement.md` §2), and its first view shows `agent/`, unexplained. | [picker-and-new-note.png](onboarding/picker-and-new-note.png), [sidebar.png](onboarding/sidebar.png) (*headless*) |
| 6 | Asking the agent | ⌘L on a line opens a card under it, with "⌘↩ to send · Esc to go back · ⌘⌫ to delete" at its foot. Typing a question and ⌘↩ shows "Connect OpenRouter: Paste a key from openrouter.ai/keys", a Key field and a Model field set to `anthropic/claude-sonnet-4.5` | The card floats over the lines below its line, by design (`docs/PLAN-threads.md:22-24`), so part of the page seems to vanish. The only choice is an OpenRouter key (`crates/pile/src/agent.rs:4-5`, `:391-414`); `README.md:56-57` says the first ⌘L offers a model on this Mac or any endpoint. OpenRouter is prepaid: "you buy credits … each request deducts its cost" ([OpenRouter pricing](https://openrouter.ai/pricing)). `openrouter.ai/keys` is text, not a link. | [ask-card-and-setup.png](onboarding/ask-card-and-setup.png); `crates/pile/src/pad/thread.rs:635-637`, `:895-901` |
| 7 | Getting out of the setup | Esc, twice: nothing. A click in the page closes the card | The card's hint row changes to "↩ to connect · ⇥ next field", so no way out is shown, and the setup's key context binds no Esc (`crates/pile/src/agent.rs:25`; Esc is bound only for Settings and Shortcuts, `crates/pile/src/lib.rs:160-175`). The card then came back unasked: when the window lost focus, on a second click below the text, after a key in the page; a click or the window coming forward shut it again. I didn't trace why. The unsent question stays as `threads/2026-10-26 1840.md`, its dot on the page's first line. | [setup-card-sequence.png](onboarding/setup-card-sequence.png) |
| 8 | Settings (⌘,) | One long page: Sync (Sign in with Cloudflare; Join your other device with a `pile-sync:…` link; any S3-compatible bucket with Account ID, Endpoint, Region, Bucket, Access key ID, Secret), Agent (OpenRouter model and key), Editor (Vim keys), Backup, then "This device writes as 01M5W4F…" | Sync is the first thing and the most technical. Signing in needs a Cloudflare account with R2 turned on, which needs a card (`research/sync-release.md:170`); the hand-made path speaks S3. A build without its client id says so by naming `PILE_CLOUDFLARE_CLIENT_ID` (`crates/pile/src/settings_page.rs:440`). The writer id is shown raw (`:1434`). Nothing shows the pile's folder. The Vim row says "Normal, Insert and Visual modes in the page; Esc to Normal" (`:2062`): words for people who know Vim. | [settings.png](onboarding/settings.png) |
| 9 | The iPhone | Today's page and the keyboard | No control on screen: the panel (files, outline, threads, and Settings at its bottom) comes from a swipe in from the left edge; the picker from pulling the page down. Only the README says so. Joining sync means pasting a link the Mac copied. Not driven today. | `crates/pile/src/touch.rs:4-6`; `crates/pile/src/sidebar.rs:646-665`; `README.md:33-34`, `:47-53` |
| 10 | Right-click | Cut, Copy, Paste; Highlight with five dots; Ask About Selection ⌘L; Page History… ⌘⇧H; on a link, Open Link, Open Link in New Window, Copy Address | The most teaching surface pile has: it shows keys. No formatting in it (`research/ui-placement.md` §1 designs it). | [context-menu.png](onboarding/context-menu.png); `crates/pile/src/pad/context.rs:38-86` |
| 11 | Private Mode (View, ⌃⌘P) | Every word on screen made up; the title's date stays | Works. Says nothing when it turns on, unlike Focus and Typewriter Mode; only the menu's tick tells. | [private-mode.png](onboarding/private-mode.png) |
| 12 | Focus and Typewriter Mode (View, F8, F9) | The first time each says what it does: "Focus Mode: all but the paragraph you're in fades; scrolling shows it all. F8 turns it off." | Good, and the pattern to copy (`crates/pile/src/lib.rs:350-400`, `crates/pile/src/settings.rs:41-47`). On Apple keyboards F8 and F9 are media keys unless Fn is held ([Apple](https://support.apple.com/en-ca/102439)), so the keys the notice names may not reach pile. | [focus-mode-notice.png](onboarding/focus-mode-notice.png) |
| 13 | Highlights | Edit → Highlight ▸ five colours and Remove; the right-click dots; `==text==` | Reachable three ways. The dots have no names until hovered `[INFERENCE: not hovered today]`. | [menus.png](onboarding/menus.png) |
| 14 | Images | `![the sidebar](assets/sidebar.png)` shows the image under its line; a click opens the viewer | Dropping and pasting work per the code (`crates/pile/src/pad.rs:1860-1935`); a dropped non-image says "Only images can be dropped into a note for now." Not exercised, to leave the clipboard alone. | `crates/pile/src/pad.rs:1882` |
| 15 | Page History (⌘⇧H) | "Find a moment…" with "Today 18:57 You +10 −11", one row per pause | Clear once found; it's in Go and the right-click menu. | [page-history.png](onboarding/page-history.png) |
| 16 | Help | Keyboard Shortcuts, and macOS's search box | The shortcuts window lists 56 rows read from the keymap: the menus' keyed items, Writing (3), Thread notes, Image viewer, Picker, and Vim's Space keys. None of the 22 editor keys in §2. `README.md:69` says Keyboard Shortcuts "lists them all". | [keyboard-shortcuts.png](onboarding/keyboard-shortcuts.png); `crates/pile/src/shortcuts.rs:102-172` |
| 17 | Turning on Vim Keys, out of curiosity | pile → Vim Keys (no key) or Settings → Editor. The caret becomes a block; nothing names the mode | What typing then does is measured in `teaching-vim.md` §3.2. | `teaching-vim.md` §1.2 |

### 1.3 What assumes the builder

- **Install and update**: `scripts/bundle.sh`, `scripts/install-latest.sh` with git hooks, `scripts/ios.sh device`
  (`README.md:17-40`). Expected for now; it decides who can try pile at all until `scripts/release.sh` and
  TestFlight exist (`docs/PLAN-roadmap.md:153-156`).
- **The terminal**: restoring a backup is `pile restore <name|latest> --to DIR` only (`README.md:96-101`); `pile
  path:line` and `pile .` need the `~/.local/bin` link the bundle script makes (`README.md:18`, `:60-62`); `pile
  sync connect | link | join …` repeats Settings (`README.md:28`).
- **Environment and files**: the pile's folder (`PILE_DIR`), the Cloudflare client (`PILE_CLOUDFLARE_CLIENT_ID`, named
  in the UI), a local or custom model (`agent.base_url` in `.pile/settings.json`, `crates/pile/src/agent.rs:4-5`), the
  agent's character (`agent/SOUL.md`, `docs/PLAN-v0-ask.md:51-55`), Vim's full key list (the top of
  `crates/pile-vim/src/lib.rs`, `README.md:91-94`).
- **The README as the manual**: the gestures, the sync steps, private mode's guarantees and the agent's limits are
  written only there and in the plans.
- **Who the first user is**: `docs/PLAN-v0-core-flows.md:8-9` sets the bar as "someone who has used Typora, iA Writer
  and Obsidian". That newcomer already knows Markdown and most of these keys; a writer coming from Notes or Docs
  doesn't (question 1, §7.3).

## 2. What is reachable how

Counted from the keymaps and menus at `57522d5` (`crates/pile/src/lib.rs:145-221`, `:449-519`;
`crates/pile-editor/src/keymap.rs:232-353`; `crates/pile/src/pad/context.rs:38-86`; `crates/pile/src/shortcuts.rs`),
leaving out the plain text keys every Mac field has (arrows, ⌥/⌘ motion, Delete, Cut/Copy/Paste).

| Reach | Count | Which |
|---|---|---|
| Controls on the first screen | **0** | The title (the date) and the window buttons |
| Menu bar items | **46** | pile 5, File 5, Edit 12 (six system items, the Highlight submenu's 6), Go 9, View 14, Help 1 |
| … with a key | 31 | Shown beside the item, and listed in Keyboard Shortcuts |
| … menu only, no key | 15 | Vim Keys, Backup Folder…, Back Up Now, Rename…, Move to Trash, five highlight colours and Remove Highlight, Line Numbers, Image Previews ▸ In Page / Under the Caret's Line, Keyboard Shortcuts |
| **Key only**: no menu, no button, not in Keyboard Shortcuts | **22** | ⌘B, ⌘I, ⌃\`, ⌃⇧\` (strike), ⌘K, ⌘1–⌘6, ⌥⌘T (insert table), ⌘⇧⌫ (delete row), ⌃⌘↑ ⌃⌘↓ (move row), ⌃⌘← ⌃⌘→ (move column), ⌃X (task), ⌘D (select word), ⌘J (jump to selection), ⇧↩ (line break), ⌘⇧V (paste as plain text) |
| Typora keys taken by pile for something else | 7 | ⌘0 ⌘= ⌘− (text size, not heading level), ⌘[ ⌘] (back/forward, not indent), ⌘L (Ask, not select line), ⌘↩ (send, not add a row) (`crates/pile/src/lib.rs:142-144`) |
| Key only, but hinted where it applies | 3 + list | ⌘↩ send, ⌘. stop, ⌘⌫ delete thread (the card's foot); the picker's and the sidebar's ↑↓↩ Esc |
| Right-click only | 4 | Open Link, Open Link in New Window, Copy Address, Reset Column Widths |
| Typed only (no key, no menu) | 9+ | Quote, bullet list, numbered list, task, code fence, rule, image, math, `[[` links (`research/ui-placement.md` §1.2 has the full list) |
| Mouse only | 3 | ⌘-click and ⌘⇧-click on a link (also in right-click), dragging a table border |
| Settings only | 2 areas | Sync (sign in, join, S3, devices, Sync now, Disconnect), the agent's model and key (also the first ⌘↩) |
| Terminal, env or file only | 6 | Restore a backup, list snapshots, open by path, choose the pile folder, the Cloudflare client, a local model |
| Gesture only (iPhone) | 2 | The panel with Settings (edge swipe), the picker (pull down) |
| Vim only (Vim off by default) | 2 | Find in the page (`/`), follow a link from the keys (`gd`) (`teaching-vim.md` §2) |

By feature, the paths a newcomer has:

| Feature | Menu bar | Key | Right-click | Seen on screen | Other |
|---|---|---|---|---|---|
| Today, other days | Go | ⌘T, ⌥⌘[ ⌥⌘] | — | the date | — |
| Other pages | Go, File | ⌘P, ⌘N, ⌘O | — | — | Finder, `pile path` |
| Headings, bold, links, lists | — | ⌘1–6, ⌘B, ⌘I, ⌘K (no list key) | — | as typed | Markdown |
| Tables | — | ⌥⌘T and five more | Reset Column Widths | the grid | pipes |
| Find in page | — | — | — | — | Vim `/` |
| Search all pages | Go | ⌘⇧F | — | — | — |
| Sidebar | View | ⇧⌘L, ⌃⌘1–3 | — | — | — |
| Ask | Go | ⌘L, ⌘↩ | Ask About Selection | card hints | — |
| History | Go | ⌘⇧H | Page History… | the notices after a crash or an outside change | `pile history` |
| Sync | — | — | — | — | Settings, `pile sync` |
| Backup | pile | — | — | — | Settings; restore only from the terminal |
| Private, Focus, Typewriter, Source | View | ⌃⌘P, F8, F9, ⌘/ | — | Focus and Typewriter explain once | — |
| Vim | pile | — | — | — | Settings |

## 3. What leans on Vim

`teaching-vim.md` §2 has the full table; the walk agrees with it. Nothing a newcomer did needed Vim except finding a
word in the page. What Vim leaves on everyone: the Space keys in Help → Keyboard Shortcuts (§1.2 row 16), the
Settings row in Vim's words (row 8), and plans whose key tables put Vim keys beside the ⌘ keys (`teaching-vim.md`
§2, verdict). The builder's other habits (§1.3) cost a stranger more than Vim does.

## 4. How other apps onboard

Notes from the apps' docs, source and bundles: Typora 1.14.15 and Obsidian 1.8.10 read in their installed bundles
without launching them, Zed and Logseq from their source on GitHub, the rest from their docs.

| App | First screen | Sample or help content | Markdown / formatting | Keys | Vim |
|---|---|---|---|---|---|
| Obsidian | Vault picker with **Quick start**, which makes `Documents/Obsidian Vault` | `Welcome.md` ("delete this note and make the vault your own") and a **Sandbox vault** of 31 notes: a branching "Start Here", one note per syntax | Live Preview; the sandbox notes | Command palette ⌘P shows each command's key; Hotkeys settings | Settings → Editor → Vim key bindings, behind a quiz: "enter the command to quit Vim without saving", else "Vim mode remains disabled to protect you" |
| Typora | **Welcome** window: Quick Start, Markdown Reference, Live Preview, Files, Themes… | 17 bundled docs (`Quick Start.md` "# Welcome", `Markdown Reference.md` "# Markdown For Typora"), opened as real documents | Live preview; Paragraph and Format menus | Menus; Quick Start's short list | None; requested since 2016 ([#187](https://github.com/typora/typora-issues/issues/187)) |
| Logseq 0.10 | A demo graph until a folder is chosen; then "Welcome to Logseq! First you need to choose a folder…" | A **3-minute tutorial written into today's journal** (`repo.cljs`), plus a skippable Quick tour | `/` menu, typed Markdown | Help → Keyboard shortcuts | Plugin only |
| Zed | **Onboarding page**: theme, base keymap (8), agents, import settings, a **Vim Mode switch** ("Coming from Neovim?"), telemetry | None (folder editor); welcome page lists actions **with their keys** (`KeyBinding::for_action_in`) | — | Command palette with keys; a hint that retires after 10 showings (`multibuffer_hint.rs`, `ResetHints`) | Switch on the first page |
| Bear 2 | No folder; notes in a database | Bear 1 had welcome notes; Bear 2 [UNVERIFIED] | Formatting bar; "check the Format menu on Mac" | Menu bar; iPad ⌘-hold overlay | None found |
| iA Writer | iCloud folder by default | Web Markdown Guide with a video | Auto-Markdown; toolbar, Format menu, palette ⇧⌘P | "The majority of the available shortcuts are visible in the main menu" | None found |
| Apple Notes | "Create a note" | None | Toolbar (Aa, checklist, table) | Menu bar | None |
| Craft | Sign-in, then spaces | Getting Started guide (seeded? [UNVERIFIED]) | `/` menu, Markdown shortcuts | ⌘⌥, shows all keys | None found |
| Linear | Workspace; demo workspace, live sessions, videos | — | Markdown in the editor | ⌘K; `?` opens a searchable key sheet; right-click menus added "for onboarding and teaching people how to use our popular keyboard shortcuts" | None |
| Superhuman | Once a mandatory 30-minute call; now self-serve: press Enter to start, a practice inbox | — | — | ⌘K shows each action's key; taught `e` and `h` first (+50 % use, activation 40 → 50 %) | — |
| Raycast | A new first-run flow (2026-05) [steps UNVERIFIED]; a "Get Started" item in the root list | Quickstart: do-this list, video | — | ⌘K action panel | — |

Sources: Obsidian [Create a vault](https://raw.githubusercontent.com/obsidianmd/obsidian-help/master/en/Getting%20started/Create%20a%20vault.md),
[Sandbox vault](https://raw.githubusercontent.com/obsidianmd/obsidian-help/master/en/Getting%20started/Sandbox%20vault.md),
[Command palette](https://raw.githubusercontent.com/obsidianmd/obsidian-help/master/en/Plugins/Command%20palette.md),
the installed `obsidian.asar` (`i18n/en.json`, `sandbox/`), [vault picker image](https://raw.githubusercontent.com/obsidianmd/obsidian-help/master/en/Attachments/Vault%20picker.png);
Typora's installed `Contents/Resources/Base.lproj/Welcome.strings` and `TypeMark/Docs/`;
Logseq [`en.edn`](https://raw.githubusercontent.com/logseq/logseq/0.10.9/src/resources/dicts/en.edn),
[`tutorial-en.md`](https://raw.githubusercontent.com/logseq/logseq/0.10.9/src/resources/tutorials/tutorial-en.md);
Zed [`crates/onboarding`](https://github.com/zed-industries/zed/tree/main/crates/onboarding/src),
[`welcome.rs`](https://github.com/zed-industries/zed/blob/main/crates/workspace/src/welcome.rs),
[PR #39724](https://github.com/zed-industries/zed/pull/39724) (single-page onboarding, v0.208.4, 2025-10-15),
[Vim docs](https://zed.dev/docs/vim); Bear [Markdown](https://bear.app/faq/how-to-use-markdown-in-bear/),
[shortcuts](https://bear.app/faq/mac-keyboard-shortcuts/); iA [Markdown Guide](https://ia.net/writer/support/basics/markdown-guide),
[shortcuts](https://ia.net/writer/support/basics/shortcuts); Apple [Notes](https://support.apple.com/en-in/guide/notes/apd441e46563/4.13/mac/26);
Craft [slash menu](https://craft-support.mintlify.site/en/introduction/slash-menu.md),
[shortcuts](https://craft-support.mintlify.site/en/introduction/shortcuts.md); Linear
[FTUE changelog](https://linear.app/changelog/2019-05-09-first-time-user-experience),
[key help](https://linear.app/changelog/2021-03-25-keyboard-shortcuts-help),
[Invisible details](https://linear.app/now/invisible-details); Superhuman
[First Round Review, 2025-04-23](https://review.firstround.com/superhuman-onboarding-playbook); Raycast
[0.59](https://www.raycast.com/changelog/macos-beta/0-59), [Quickstart](https://manual.raycast.com/quickstart).

What the evidence says across them:

- **Checklists and timed tips didn't move anything at Superhuman**: "we experimented with checklists, tooltips, and
  timed nudges. These yielded zero impact"; half the users finished each checklist task, 30 % all of them, and
  activation didn't change ([First Round](https://review.firstround.com/superhuman-onboarding-playbook)). What
  worked there was doing the real thing in a safe place, and teaching a key at the moment it's needed ("Undo Send"
  taught while sending).
- **Up-front tutorials are skipped and forgotten**; help pulled by what the person is doing works better, and must be
  easy to dismiss and to bring back ([NN/g, 2023](https://www.nngroup.com/articles/onboarding-tutorials/)).
- **Throwaway spaces lose writing.** Logseq's demo graph ("changes will not be saved") kept one person stuck "30+
  minutes" ([forum](https://discuss.logseq.com/t/update-logseq-how-where-open-local-folder/16579)); Obsidian's sandbox
  turned out "much more permanent than expected" ([forum](https://forum.obsidian.md/t/move-sandbox-from-help-to-vault/83660)).
- **Menus are the native teaching surface**: "Excluding commands from the menu bar — even infrequently used or
  advanced commands — risks making them difficult for everyone to find" ([Apple HIG, the menu bar](https://developer.apple.com/design/human-interface-guidelines/the-menu-bar)).
  Help's search box finds any menu item by name, and ⇧⌘? opens it ([Apple](https://support.apple.com/en-us/102650)).
- **Vim**: Zed offers it on the first page to people "coming from Neovim"; Obsidian hides it behind a quiz; Typora has
  declined it for ten years. None found teaches Vim inside the app.

## 5. Patterns, judged for pile

pile's own rules bear on these: "pile never inserts anything into your writing" (`docs/PLAN-v0-core-flows.md:36`);
"No account, no telemetry" (`docs/PLAN-roadmap.md:57`); setup "happens the first time you press ⌘L … never at
launch" (`docs/PLAN-v0-ask.md:108`); and the page already teaches Markdown in place (W1–W10).

| Pattern | For | Against | Verdict |
|---|---|---|---|
| **A welcome page written in pile** that teaches by doing | Uses the editor itself, so every lesson is the real thing (Typora, Obsidian, Logseq); cheap (one Markdown file); the user can keep, change or delete it; ticking its tasks is pile's own checkbox | Goes stale when keys change unless checked; where it lives is a real choice (below); people delete it unread [no published rate found] | **Yes**, as a page in a new pile, opened on its first launch, and from Help → Welcome to pile |
| **Seeding today's page** (Logseq) | Lands exactly where the person writes | Breaks "pile never inserts anything into your writing"; the first day's page becomes a tutorial to delete | **No** |
| **A page the app keeps outside the pile** (a sandbox, Neovim's tutor) | Never touches the user's files or sync | Writing done there is lost or confusing (Logseq, Obsidian above) | **No** for the welcome; TeachVim's Learn page asks the same (`teaching-vim.md` §6.4) |
| **Empty-state hint** on an empty day page | Answers the first screen's three questions (what, where, next) without adding a file; gone at the first key | Seen only on empty pages; must read the keymap or go stale | **Yes**: one quiet line under the caret, its keys read from the keymap (as Zed's welcome page does), until each named key has been used once |
| **Progressive tips** at a moment | The kind with evidence: a key taught when it's needed (Superhuman's Undo Send), capped and resettable (Zed's 10-showing hint); pile already does it for Focus and Typewriter | Each needs a trigger and a counter; timed or generic tips did nothing (Superhuman) | **A few**, tied to actions: first selection (⌘L), Vim habits while Vim is off (`teaching-vim.md` §6.3 F), a dead ⌘F (until the bar exists) |
| **First-run checklist** as chrome | Shows progress | Zero effect on activation at Superhuman; extra UI against "calm" | **No**; the welcome page's task boxes are the checklist, in a file |
| **A Zed-style setup page at launch** (theme, keys, Vim, agent, sync) | One place for choices | pile has few choices; sync and agent need accounts, and the Ask plan says never at launch | **No**; each setup at its moment (Ask on first ⌘↩, sync in Settings, Vim offered on habit) |
| **Menu-discoverability pass** | Native; free Help search; Keyboard Shortcuts follows automatically (`crates/pile/src/shortcuts.rs:102-122`); Linear made right-click menus to teach keys | Some work: a Format menu and actions for the four table commands (`research/ui-placement.md` §1.7, §1.9) | **Must**, first |
| **Asking the agent** "how do I…" | Planned: a `pile` skill compiled into the app (`docs/PLAN-roadmap.md:124-127`) | Needs a model and key first, which is a stuck point itself | **Later**, after the setup offers a model on this Mac |
| **A short video** | Shows gestures and the agent at a glance | Goes stale; off the page; no view data found | **Later**, on the website, linked from Help |
| **Nothing** | Zero cost; Apple Notes manages | Notes has a visible toolbar; pile's core is keys and an agent you can't see | **No** |

## 6. Finding what the builder can't see

### 6.1 Methods, judged

Summarised from the sources below; the cost estimates are mine `[INFERENCE]`.

| Method | What it is | Cost | Finds | Misses | Verdict |
|---|---|---|---|---|---|
| **Cognitive walkthrough** | Step through a task as a new user and ask, at each step, "Will the user know what to do?" and "Will they know they did the right thing?" (Spencer's two questions, from Wharton et al.'s four) | 2–3 h, with one outsider | Steps whose only path is a key; missing feedback. Spencer's predicted 6 of the 9 problems a later test found | Anything off the script; the builder's defensiveness ("No defending a design") | **First**, a morning |
| **Heuristic review** | Judge screens against Nielsen's ten; 3–5 evaluators | 1–2 h each | For keyboard-first apps: #6 recognition over recall, #1 visibility of modes and status ("at least two visual indicators"), #7 accelerators as extra paths, #10 help | Whether people care | **Light**: you, one friend, an LLM pass |
| **First-use sessions, 3–5 people** | Think-aloud, tasks without the UI's words, recorded | ~1 day a round plus recruiting | Wrong mental models, undiscovered ⌘L, "where did my text go?" | Week-two habits; some sets of 5 find only 55 % (Faulkner) | **Core**: two rounds a week apart |
| **AI "novice" runs** | An LLM drives the app with a persona, thinking aloud | Hours to set up, tokens per run | Ambiguous labels, missing paths. "If ChatGPT can't find it, you probably have a problem" (MeasuringU) | Boredom, giving up; agents know Markdown and Vim, over-report (95 non-problems vs 9 in one study), and are weak at text editing | **Pre-filter only**, never evidence |
| **Local stumble counts** | Counts kept on the device, shown to the person, sent only by them | 1–3 days | Undo right after an action (undo and erase revealed over 80 % of severe problems in Akers et al.), dead keys, menu use of keyed actions | Why it happened; people who don't opt in | **Yes**, mostly from what the edit log already holds (§6.3) |
| **TestFlight beta** | Mac and iPhone builds to up to 10,000 external testers; builds last 90 days; testers send screenshots with notes; per-tester session counts | Hours, plus Beta App Review for the first external build | Crashes, install friction, who stopped opening it | Silent quitters' reasons | **The channel** for the rest, once `scripts/release.sh` exists |
| **A week's diary** | Prompts on days 1, 3, 7 | ~15 min a day | Habit, sync trust, "I forgot it existed" | First-minute detail | **Yes**, with the session people |

Sources: [Spencer 2000](http://facweb.cs.depaul.edu/cmiller/eval/p353-spencer.pdf),
[NN/g cognitive walkthroughs](https://www.nngroup.com/articles/cognitive-walkthroughs/),
[ten heuristics](https://www.nngroup.com/articles/ten-usability-heuristics/),
[recognition and recall](https://www.nngroup.com/articles/recognition-and-recall/),
[modes](https://www.nngroup.com/articles/modes/), [accelerators](https://www.nngroup.com/articles/ui-accelerators/),
[thinking aloud](https://www.nngroup.com/articles/thinking-aloud-the-1-usability-tool/),
[five users](https://www.nngroup.com/articles/why-you-only-need-to-test-with-5-users/),
[Faulkner 2003](https://link.springer.com/article/10.3758/BF03195514),
[task scenarios](https://www.nngroup.com/articles/task-scenarios-usability-testing/),
[consent](https://www.nngroup.com/articles/informed-consent/),
[UXAgent](https://arxiv.org/abs/2504.09407), [Synthetic Heuristic Evaluation](https://arxiv.org/abs/2507.02306),
[MeasuringU tree test](https://measuringu.com/chatgpt4-tree-test/),
[NN/g synthetic users](https://www.nngroup.com/articles/synthetic-users/),
[Lost in Simulation](https://arxiv.org/abs/2601.17087), [OpenAI CUA](https://openai.com/index/computer-using-agent/),
[Anthropic computer use](https://docs.anthropic.com/en/docs/agents-and-tools/tool-use/computer-use-tool),
[Akers et al. 2009](https://research.google/pubs/undo-and-erase-events-as-indicators-of-usability-problems/),
[Key Promoter X](https://plugins.jetbrains.com/plugin/9792-key-promoter-x),
[JetBrains Productivity Guide](https://www.jetbrains.com/help/idea/productivity-guide.html),
[VS Code telemetry](https://code.visualstudio.com/docs/configure/telemetry),
[TestFlight overview](https://developer.apple.com/help/app-store-connect/test-a-beta-version/testflight-overview),
[external testers](https://developer.apple.com/help/app-store-connect/test-a-beta-version/invite-external-testers),
[diary studies](https://www.nngroup.com/articles/diary-studies/).

### 6.2 AI novices with this repo's tooling

What exists:

- **`session_replay`** (`crates/pile/examples/session_replay.rs`) already has the safe half of a driver: a fresh
  scratch pile per run with `HOME` and the sync account moved away (`:377-382`), keys only while that pile's window
  is in front (`:400-417`), the shared `/tmp/drive/screen.lock` (`:338-359`), a frame after every key and a contact
  sheet with `index.html` (`:457-554`). It replays a fixed script and refuses clicks and Vim sessions (`:18-20`).
- **`snapshot`** (`crates/pile/examples/snapshot.rs:1-10`, `:143-188`) renders the real window offscreen after keys,
  a scroll, a right-click or a fake model's answer, and Settings or Keyboard Shortcuts; it never takes the screen.
- **The writing sessions** (`crates/pile-editor/tests/sessions/*.session`) are where a found stumble becomes a test.

What a persona runner would add `[INFERENCE: design, not built]`: a loop of screenshot → model → one action (a key
chord, text, a click inside the scratch window, a scroll, ⇧⌘? and a menu name typed into Help's search, which works
with the menu bar hidden) → screenshot, with a think-aloud sentence per step and a stop at "done" or "I give up"; the
run's frames, transcript and the scratch pile's edit log saved like `session_replay`'s. Personas: "writes in Notes
and Docs, has never used Markdown or Vim", "lives in Obsidian", "a developer who uses Vim". Tasks: the five in §6.4.

What today's run says about running it:

- **Not on Sahil's screen while he works.** Headful batches had to wait for 90 s of idle time, and a click aimed at
  the auto-hidden menu bar landed in another app's window until the driver refused points off the scratch window.
  Run it in a second macOS user session or a VM (Anthropic's own advice is "a dedicated virtual machine or
  container"), or headless.
- **Headless can't do everything**: no menu bar, no Help search, no system panels, and in my run the thread card
  didn't draw after ⌘L in `snapshot` while it did in the real window.
- **The agent key**: a persona can't try Ask on a shared Mac without replacing the real key, since every pile reads
  the same keychain item (`crates/pile/src/agent.rs:133`, `:184`). A scratch run needs the fake model `snapshot` uses
  (`crates/pile/examples/snapshot.rs:44-67`) or a local endpoint in the scratch `settings.json`.
- **It knows too much.** I am such a novice and I typed `- [ ] ` because I know Markdown; an agent will too. What it
  can show is where nothing on screen leads anywhere (rows 3, 4, 7, 8 of §1.2 were all visible to a reader of
  screenshots), not where a person gives up.

### 6.3 Local stumble counts, mostly from what pile already logs

The edit log already records, per change, when it happened and where it came from: `key`, `paste`, `undo`, `redo`,
`aid` (a writing aid: list continuation, Tab nesting), `meta`, `ext` (`docs/PLAN-v0-edit-log.md:100-107`). So these
can be counted from logs on the device, with no new logging and no text leaving it:

- `undo` within a few seconds of an `aid`: the writing aid surprised the writer.
- `undo` of a burst of `key` records: keys ran as something else (Vim's slip; `teaching-vim.md` §6.3 D).
- delete-then-retype of the same span within seconds `[INFERENCE: heuristic to tune]`.

What the log can't see needs a small opt-in counter file in `.pile/`, readable in the app, never sent unless the
person sends it (pile has no telemetry, `docs/PLAN-roadmap.md:57`):

- **Dead chords**: a ⌘ or ⌃ chord nothing handled (⌘F today). GPUI reports each resolved keystroke with the action
  that took it, or none (`App::observe_keystrokes` and `KeystrokeEvent` in gpui-pre 0.3.9, `src/app.rs:2557`,
  `:3472`); keys an interceptor takes, like Vim's, aren't reported.
- **Menu use of a keyed action** (Key Promoter X's idea; VS Code records `from: 'menu' | 'keybinding'`).
- **Esc that changed nothing** (the setup card).
- **Time to first**: first ⌘P, first ⌘L, first answer, first sync, first iPhone open.
- **Help-search words** `[UNVERIFIED for GPUI]`: AppKit hands an app the typed string through
  `NSUserInterfaceItemSearching` ([Apple](https://developer.apple.com/documentation/appkit/nsuserinterfaceitemsearching)).

### 6.4 Two weeks, as tasks

| When | Task | Watch for |
|---|---|---|
| Day 1, morning | Cognitive walkthrough on a new macOS user account, with one person who didn't build pile. Tasks: write today's first thought; find yesterday's page; get a summary of the week from the agent; make the iPhone show today's page; take back a paragraph deleted an hour ago | Steps whose only path is a key; no feedback after an action; jargon (R2, S3, thread, writer id) |
| Day 1, afternoon | Heuristic pass (#1, #6, #7, #10) and an LLM pass over this walk's screenshots, three runs, keeping what recurs | Things no screen leads to |
| Day 2 | Fix what both flagged that is small (§7.2 items 1–3 are already known) | — |
| Day 2–3 | Consent form (recording opt-in, made-up notes welcome, the agent sends text to a provider), five tasks in the person's words ("Something happened at lunch you want to remember"; "you'll be away from your Mac tomorrow…"), a scratch pile per person, a local model for Ask so no one's key is needed | — |
| Day 3–5 | Five recorded sessions (QuickTime with the microphone, plus a key overlay or the counters, since keys don't show on screen): three writers who don't use Vim, two developers who do | Time to the first typed character; whether anyone finds ⌘L, ⌘P, the sidebar or Settings unaided, and how (menu, Help search, right-click); what they think a "page" or "thread" is; whether they believe it saved; whether Vim users look for Vim and non-Vim users trip into it |
| Day 6–7 | Fix what stopped two or more of five | — |
| Week 2 | TestFlight to the same five plus a few strangers (once releases exist); a diary on days 1, 3, 7; three short sessions with new people on the fixed build; on day 14, ask them to look at their counters and send them if they like | Days with no entry; "I forgot to open it"; sync doubts; Ask used past the first try; dead chords and undo-after-aid in the counters |

## 7. Recommendation

### 7.1 A first-run flow (mock)

**1. The first launch of a new pile** (pile made the folder) opens a page in it, `Welcome to pile.md`, written in
pile and teaching by doing; later launches open today's page as now. Rendered by pile from the Markdown below
(*headless*):

![The welcome page, rendered by pile](onboarding/mock-welcome-page.png)

```markdown
# Welcome to pile

pile is one page a day to write on, any other page you want, and an agent you can ask about what you wrote. Every
page is a Markdown file in a folder you own, `~/Pile` on this Mac. There's no Save: every keystroke is kept, and
every change can be taken back.

Try things here; nothing on this page touches your notes. Tick each box as you go (click it). Delete the page
whenever you like: File → Move to Trash. Help → Welcome brings it back.

## Write
- [ ] ⌘T opens today's page, in `days/`. ⌘[ comes back here.
- [ ] Start a line with `# ` and a word: a heading. ← at its start shows the `#` again.
- [ ] `- ` starts a list, `- [ ] ` a task, `> ` a quote. Enter continues them, Enter on an empty one ends them, Tab nests.
- [ ] Select a word and press ⌘B (or type `**` around it). ⌘/ shows every marker on the page; ⌘/ again hides them.

## Find
- [ ] ⌘P finds a page by name. A name that isn't there offers New note.
- [ ] ⌘⇧F searches the words of every page. ⌘F searches this one.
- [ ] ⌥⌘[ and ⌥⌘] step through your days. ⌘⇧L shows the folder and this page's headings.

## Ask
- [ ] Select a sentence and press ⌘L. Write a question in the card, then ⌘↩. The first time, pile asks where to
      send it: an OpenRouter key, or a model on this Mac. The agent reads your pile; it can't change it.

## Nothing is lost
- [ ] ⌘⇧H lists this page's moments. ↩ puts one back, and ⌘Z takes that back.
- [ ] pile → Settings… (⌘,) syncs with your iPhone and other Macs, and picks a backup folder.

## When you know your way
Every command is in the menu bar with its key; Help → Keyboard Shortcuts lists them all, and the search box in Help
finds any of them by name. If you type with Vim, pile → Vim Keys turns its keys on.
```

Three lines need fixes first: "⌘F searches this one" (the find bar), "or a model on this Mac" (the setup), and
"lists them all" (the Format menu). Each line's keys would be checked against the keymap by a test, as Keyboard
Shortcuts reads them (`crates/pile/src/shortcuts.rs:76-101`), so the page can't drift `[INFERENCE: design]`.

**2. ⌘T: today's page, empty, with one hint line** that is drawn, not text, goes at the first key, and returns on an
empty day page until each key it names has been used once:

```text
 ●  ●  ●                        Monday, 26 October 2026
─────────────────────────────────────────────────────────────────────────────
     |
     Today's page, saved as you type in ~/Pile/days.
     ⌘P another page · ⌘L ask about a line · Help → Welcome to pile
```

**3. The first ⌘↩ in a thread** offers the model choices with a way out:

```text
     ┌───────────────────────────────────────────────────────────────────┐
     │ What did I write today?                                           │
     ├───────────────────────────────────────────────────────────────────┤
     │ Where should questions go?                                        │
     │  ● A model on this Mac   Ollama at localhost:11434 · llama3.2     │
     │  ○ OpenRouter            paste a key from openrouter.ai/keys ↗    │
     │                                                                   │
     │ ↩ connect · ⇥ next · Esc not now (your question stays here)       │
     └───────────────────────────────────────────────────────────────────┘
```

**4. Later moments**, each once: Vim habits with Vim off (`teaching-vim.md` §6.3 F); a dead ⌘F until the bar exists
("Find in the page is coming; ⌘⇧F searches every page"); Settings' Sync section leading with what it needs (a
Cloudflare account with R2, which asks for a card) before the button.

### 7.2 What to fix first

1. **⌘F.** The most expected key on a Mac does nothing; the find bar is planned (E7) and its core is built. Also
   `teaching-vim.md` §6.1's first item.
2. **The setup card.** Esc closes it and it stays closed; offer a model on this Mac (the README already promises it,
   `README.md:56-57`) or fix the README; make `openrouter.ai/keys` a link; say the question is kept. Find why it comes
   back (§1.2 row 7).
3. **The menu pass.** A Format menu holding the 22 key-only commands and the block kinds with no key
   (`research/ui-placement.md` §1.7, §1.9), Open Link with a key (`teaching-vim.md` §6.1), an About item, Help →
   Welcome to pile. Keyboard Shortcuts then lists them by itself, and `README.md:69` becomes true.
4. **Say where the pile is.** The welcome page and the hint line name `~/Pile`; Settings shows the folder with Show in
   Finder. Choosing it (Journal Folder…, `docs/PLAN-roadmap.md:195-196`) before strangers bring an existing folder.
5. **The welcome page and the empty-day hint** (§7.1).
6. **Then the two weeks** (§6.4), starting with the walkthrough, which needs nothing built.

Smaller, from the walk: name Private Mode when it turns on, as Focus Mode is named; mention Fn with F8/F9 on Apple
keyboards (or a second key); explain the line's age the first time it shows; say what `agent/` is when the sidebar
first shows it; keep `PILE_CLOUDFLARE_CLIENT_ID` and the raw writer id out of Settings' text.

Release prerequisites, not onboarding, that decide who can try pile at all: a signed Mac build and TestFlight
(`docs/PLAN-roadmap.md:153-156`), the Cloudflare client baked in (`research/sync-release.md:138-140`).

### 7.3 Questions for Sahil

1. **Who is the first stranger?** `PLAN-v0-core-flows.md:8-9` aims at people who already use Typora, iA Writer and
   Obsidian. If that's v1's newcomer, the welcome page can be shorter and the menu pass matters more than Markdown
   teaching; if it's anyone with a Mac, the Format menu and the welcome page both matter.
2. **Where the welcome page lives**: a real page in a new pile (recommended), a page the app keeps outside the pile,
   or nothing. And whether pile ever adds it to a folder it didn't create (I'd say no).
3. **First launch**: open the welcome page, or today's page with the hint pointing to it?
4. **Ask for strangers**: is a model on this Mac in the setup a must before anyone else tries Ask, given OpenRouter
   is prepaid and the first ⌘↩ is a key form today?
5. **Counters**: are opt-in counts kept in `.pile/`, shown to the person and sent only by them, within "no
   telemetry"?
6. **The first five people**: who (writers without Vim, Vim users, both), in person or remote, and on whose Mac?
7. **AI novice runs**: worth building (§6.2), and where they run (a second macOS user, a VM, headless only)?
8. **The setup card coming back** (§1.2 row 7): known, or new?

## 8. After the fixes: the first run walked again (2026-10-31)

Built from the working tree on 2026-10-31 and walked headless with `crates/pile/examples/snapshot.rs` (the doc's
§1.1 scratch recipe: `HOME=/tmp/fr-walk/home`, `PILE_DIR=$HOME/Pile`, `PILE_SYNC_ACCOUNT=fr-walk-scratch`, a phone
pile beside it with `PILE_SNAPSHOT_PHONE=1`), one process per step on the same pile; nothing headful, no keychain
writes, no sign-in. Every image below is *headless*. The script was `/tmp/fr-walk/walk.sh` (since deleted).

**Decisions taken** (principle 7, opinionated defaults with no walls):

- **First launch with no pile chosen**: pile makes `~/Pile` without asking (`PileDir::from_env`, unchanged) and
  *says so*: the welcome names the folder with Show in Finder, the empty-day hint names `~/Pile/days`, and Settings
  has a Pages section with the folder and Show in Finder. A question before the first word would be a wall;
  choosing another folder in the app (Journal Folder…) is still open (`PLAN-roadmap.md` "Also open").
- **The welcome is drawn, not a file** (§7.3 question 2): it sits under the first line of today's empty page in a
  new pile (no file with anything in it outside hidden folders), goes at the first key, and once anything has been
  written in the pile (`editor.welcomed` in `.pile/settings.json`) it never comes back, even on an emptied page.
  Nothing is written into the pile for it. Measured launches (`PILE_BENCH`) never show it.
- **No model on this Mac in the setup**: the README stops promising one (§7.2 item 2, the "fix the README" branch).

| # | Step | What it shows now | Image |
|---|---|---|---|
| 1 | First launch, empty pile | `~/Pile` holds `agent/`, `days/`, `.pile/`. Under the caret: "Welcome to pile", three lines (what pile is; every page a Markdown file in `~/Pile`, Show in Finder; no Save, every moment kept), "This is today's page…", ⌘P / ⌘⇧L (and the sidebar button) / ⌘L / ⌘⇧H read from the keymap, a Vim keys switch, "Notes in Obsidian? Import a vault…" (Import's action, offered only when it's registered), and once the pile syncs a line to its recovery kit in Settings | [light](onboarding/after-01-welcome.png), [dark](onboarding/after-01-welcome-dark.png) |
| 1p | The same on the phone | Gestures instead of keys (swipe in from the left edge; pull the page down), the folder as "pile's folder in the Files app"; no Vim or import | [light](onboarding/after-01-welcome-phone.png), [dark](onboarding/after-01-welcome-phone-dark.png) |
| 2 | The first key | The welcome is gone; `welcomed: true` kept | — |
| 3 | A pause | The line's age says what it is the first pause it shows: "You, just now — when this line last changed, and who changed it"; from the next pause in that session only the age (kept as `line_age_explained`). A pause and a quit before any other pause shows it again next launch | [image](onboarding/after-03-line-age.png) |
| 4 | The next day, today empty | Two quiet lines: "Today's page, saved as you write, in ~/Pile/days." and "⌘P another page · ⌘⇧L the sidebar · ⌘L ask about a line"; each key drops out once used, the hint goes with the last (`hint_keys_used`). Phone: "swipe in from the left for your pages · pull down to find one" | [light](onboarding/after-05-empty-day.png), [dark](onboarding/after-05-empty-day-dark.png), [phone](onboarding/after-05-empty-day-phone.png) |
| 5 | ⌘⇧L | Files lists "agent/  the agent's skills and notes" (only the pile's own `agent/`); the hint has dropped ⌘⇧L | [image](onboarding/after-06-sidebar.png) |
| 6 | ⌃⌘P | The first time in a pile, a notice: "Private Mode: every word on screen is made up, for showing pile or a screenshot. Your files keep the real words. ⌃⌘P turns it off." (tested in `first_run.rs`; the headless snapshot's window isn't one pile registered, so its image shows no notice) | — |
| 7 | ⌘L, a question, ⌘↩ with no agent | The setup card: openrouter.ai/keys a link, "Your question stays in the note. Not now? Esc, and connect later in pile → Settings… → Agent; then ⌘↩ sends it.", "Esc not now". Esc leaves it (fixed 2026-10-26, `threads.rs`) | [image](onboarding/after-09-ask-setup.png) |
| 8 | Settings, not syncing | Under Sign in with Cloudflare: "New to Cloudflare? It runs servers for much of the web, and a free account is enough: pile keeps your notes in R2, Cloudflare's file storage, in your own account. R2 is free up to 10 GB, years of writing, but turning it on asks for a card." with a link to [R2's pricing](https://developers.cloudflare.com/r2/pricing/) (card requirement: [Cloudflare community](https://community.cloudflare.com/t/why-using-r2-free-tier-involves-giving-card-info/945179), checked 2026-10-31). Agent: openrouter.ai/keys a link and "A question asked before waits in its note: ⌘↩ there sends it." Pages: the folder, Show in Finder | [light](onboarding/after-10-settings.png), [dark](onboarding/after-10-settings-dark.png) |

Already fixed before this pass, checked against the code: ⌘F (the find bar, Edit → Find); the setup card closing with
Esc and staying closed, its question kept, its key page a link (2026-10-26). Still open from §7.2: the Format menu
(⌘B, ⌘1–6, ⌘K aren't in a menu; the README now says so instead of "lists them all"), F8/F9 needing Fn on Apple
keyboards, the raw writer id in Settings, choosing the pile's folder in the app, and §6.4's sessions with people.

## Sources

Repo (at `57522d5`): `README.md`; `docs/PLAN-roadmap.md`, `PLAN-v0-core-flows.md`, `PLAN-v0-ask.md`,
`PLAN-v0-edit-log.md`, `PLAN-threads.md`; `docs/research/editor-core/writing-feel.md`, `ui-placement.md`,
`sync-release.md`, `teaching-vim.md`; `crates/pile/src/{lib.rs, settings.rs, settings_page.rs, agent.rs, shortcuts.rs,
sidebar.rs, touch.rs, pad.rs, pad/context.rs, pad/thread.rs}`; `crates/pile-editor/src/keymap.rs`;
`crates/pile-core/src/pile.rs`; `crates/pile/examples/{session_replay.rs, snapshot.rs}`.

Outside, all checked 2026-10-26: the links in §1.2 (Apple function keys, OpenRouter pricing), §4 (each app's docs,
source and the cross-app evidence) and §6.1 (methods). The app-by-app notes behind §4 and the method notes behind §6
were gathered for this note and are summarised here; claims marked `[UNVERIFIED]` there are marked the same here.
