# Teaching Vim keys: how much pile leans on them, the learning curve, and teaching them in place

Research for a discussion with Sahil, 2026-10-26. No product code or PLAN changes. Repo citations are
`file:line` as of today (the files are changing, so a line can move). Outside facts were checked today and
link to their source. `[INFERENCE]` marks what I concluded but didn't observe. I didn't open Sahil's notes or
settings. The measurements in §3 drove pile's own Vim (`crates/pile-vim`) headless, from a throwaway crate in
`/tmp` (since removed) that feeds keys to `Vim::key` and applies the effects to the text as the pad does, without
the page's marker stops (`Ctx::page: None`) and without a window (a leader key is counted, not opened). Its
corpora were public texts. No headful run: Sahil was at the Mac, and nothing here needed the window. A sibling
note, `research/onboarding.md`, covers the first run as a whole; this one is only about Vim.

> "Being comfortable with modal editing / hjkl as navigation makes it very smooth to use, but how much of a
> learning curve is it? How can we plan to teach these the same way we can for Markdown?" … "a lot of
> shortcomings don't show up because I am the builder."

The model to match is how the page teaches Markdown: a heading's `#`s show on the caret's line, and ← steps into a
list or quote marker and shows it as editable source, "so a writer learns the Markdown behind what the page
draws" (`research/editor-core/writing-feel.md:252-256`, `:281-282`). No manual, nothing to turn on, nothing in the
way of someone who already knows.

## Summary

| Question | Answer |
|---|---|
| How much does pile lean on Vim? | Little. Vim keys are off by default (`crates/pile/src/settings.rs:78`), Mac only, and each of the eight Space keys has a ⌘ twin. Two things only Vim does today: **find in the page** (`/`; the ⌘F bar is still planned) and **following a link from the keyboard** (`gd`; otherwise ⌘-click or right-click). One place Vim shaped everyone's page: the single monospaced family is justified partly by Vim's block caret (`crates/pile/src/style.rs:72-74`). |
| How steep is the curve? | Nobody has measured how long it takes to get comfortable. What is solid: the basics take about 30 minutes in a tutor; mode errors happen to novices and to experts; showing the mode cuts them, a little. Vim is a developer habit (24 % of developers used it regularly in 2025), off by default or absent in writing apps. |
| What a newcomer meets in pile | A page opens in Normal mode and only the caret's shape says so. Measured: of 500 sentences from a novel typed into a page in Normal mode, **46 % rewrote existing text** before Insert mode began and **8 % fired a Space key** (picker, Ask, Today…); every sentence then went in as text missing its first letters, often in the wrong place. A stray `x` also replaces what ⌘C copied. |
| What a Vim user meets | 18 of vimtutor's 33 lessons work as taught, 5 partly, 10 not. An unsupported command doesn't fail; its letters run as other commands (`"ayy` starts Insert mode and types `yyj"ap`; `ma` the same). `jk` always leaves Insert mode, and 21 in every 1,000 words of Dutch Wikipedia text contain it. |
| What to teach in the page | In order: say what Vim keys are once when they're turned on, and name the mode; refuse unsupported commands by name; a which-key card after a 1 s pause on a pending key, with the ⌘ twin beside each row; a notice when a typing burst ran as commands, with one ⌘Z to undo it; Help → Vim generated from pile-vim, with your own counts; a Learn page written as a pile page that checks itself. Later and opt-in: "next time" hints, for Mac keys as well as Vim. Not: blocking keys, Vim on by default, a Vim question at first launch. |
| When to offer Vim | Once, when Vim habits show while it's off (`:w` then Return typed as text; Esc then `dd`, `:w` or `jk`), and in Settings with one line saying what it does. |
| How we'd know it works | Counts kept on the device and shown to the person, never sent (pile has no telemetry); sessions with three kinds of testers on a scratch pile; every tutorial exercise also a writing session. Targets in §7. |

## 1. pile's Vim today

### 1.1 Where it lives and what's on

- **The engine** is `crates/pile-vim`, a state machine with no GPUI: a key and the page's text go in, effects come
  out, and the pad applies them through the editor, "so every vim edit is an ordinary, undoable, logged change"
  (`crates/pile-vim/src/lib.rs:1-3`). It moved out of pile so the writing-sessions harness runs the real Vim
  (`docs/PLAN-editor.md:589-591`).
- **The host** is the pad. A keystroke interceptor offers each key to the context menu, the `[[` list, the
  frontmatter fold, a thread card and then Vim (`crates/pile/src/pad.rs:514-534`). Vim takes keys only while the
  page has the caret and no card is open; ⌘, fn and ⌥ keys (but not ⌃⌥) go past it
  (`crates/pile/src/pad.rs:2332-2339`).
- **Off by default.** `editor.vim` is `false` in `.pile/settings.json` (`crates/pile/src/settings.rs:23-25`,
  `:78`). It turns on from pile → Vim Keys (`crates/pile/src/lib.rs:453`, no key) or Settings → Editor → Vim keys
  (`crates/pile/src/settings_page.rs:2043-2059`), for every window (`crates/pile/src/lib.rs:267-283`). Settings
  hides it on the iPhone (`crates/pile/src/settings_page.rs:1681-1683`), so the phone has no Vim.
- **Where it came from.** Sahil's Obsidian vault ran `vimMode: true` with `.obsidian.vimrc` = `imap jk <Esc>`
  (`docs/research/notes-corpus.md:14`, `:43`). pile copies that: `jk` within a second leaves Insert mode
  (`crates/pile/src/pad.rs:74-75`, `:2402-2431`; `docs/PLAN-v0-core-flows.md:223`). `jj` isn't there, and
  neither can be changed.
- **Tested** by writing sessions that start in Normal mode (`vim: normal`, `crates/pile-editor/src/tests/sessions.rs:20-23`,
  `:796-799`): S49 and S50 (Tab and ⇧Tab on items) and S51 (line motions on the page)
  (`crates/pile-editor/tests/sessions/49-vim-tab-in-normal-mode.session`, `…/51-vim-line-motions-on-the-page.session`;
  `docs/research/editor-core/writing-sessions.md:17-18`, `:29`). Headful replay refuses them, since a scratch pile
  starts with Vim off (`docs/PLAN-editor.md:591`).

### 1.2 What a person sees

- **Normal mode:** a solid block over the character (`crates/pile/src/pad.rs:2278-2280`;
  `docs/PLAN-v0-core-flows.md:231-235`). **Insert mode:** the thin caret, exactly what pile shows with Vim off.
- **The title bar's right side** shows the keys of a command being typed, the `:` or `/` line, or `VISUAL` /
  `VISUAL LINE` (`crates/pile-vim/src/lib.rs:295-317`, `crates/pile/src/pad.rs:2305-2318`). Nothing names Normal or
  Insert mode. Vim itself does the opposite: `'showmode'` prints Insert, Replace and Visual on the last line and
  leaves Normal blank (`/usr/share/vim/vim91/doc/options.txt:7880-7883`). With the window unfocused, Normal mode
  shows no caret at all (`docs/PLAN-roadmap.md:140`).
- **Every page opens in Normal mode** (`crates/pile/src/pad.rs:1167-1169`; `docs/PLAN-v0-core-flows.md:237`):
  after ⌘P, ⌘T or a link, the next letter is a command.
- **Turning Vim on says nothing.** Focus and Typewriter Mode explain themselves once ("Typora's users took the
  modes for bugs", `crates/pile/src/settings.rs:41-47`, `crates/pile/src/lib.rs:370-399`); Vim Keys has no such line.
- **Help → Keyboard Shortcuts** lists Vim's eight Space keys under "Vim, in Normal mode" and nothing else of Vim
  (`crates/pile/src/shortcuts.rs:160-172`). No motion, operator or text object is written down anywhere in the app.
- **Unknown keys** are dropped silently (`cancel`, `crates/pile-vim/src/lib.rs:570-573`); an unknown `:` command
  does nothing and says nothing (`:1576-1586`).

### 1.3 What it covers

Normal, Insert, Visual and Visual Line; counts; `h j k l w b e W B E 0 ^ $ gg G { } f F t T ; , % + - gj gk`,
Ctrl-D/U; `d c y > <` with any motion or text object (`iw aw iW aW`, quotes, brackets, `ip ap`); `x X s S r D C Y
p P J ~ u` Ctrl-R; `i a I A o O` (`o` on a list item continues the list); `.`; `/ ? n N * #` (plain text,
smartcase); `:w :q :wq :x :N`; Tab/⇧Tab nest list items; `gd`/`gD`; Space as leader. Yanks and deletes go to the
system clipboard (`crates/pile-vim/src/lib.rs:5-12`; `docs/PLAN-v0-core-flows.md:219-239`). Listed as not yet:
registers, marks, macros, Replace mode, Visual Block, `.` after a Visual change, regex search
(`docs/PLAN-v0-core-flows.md:238-239`). Two behaviours matter for prose:

- **`j`, `k` and the arrows move by display row** in Normal and Visual mode (Sahil, 2026-11-20, after his feedback of
  2026-11-12, "weird behaviour of j/k when moving in the same line which is long": his own Neovim has LazyVim's
  `j` as `v:count == 0 ? 'gj' : 'j'`). A paragraph written without hard line breaks is one line, so wherever a line
  is longer than the column (106 characters at the base width, `docs/PLAN-v0-core-flows.md:184-186`), `j` goes down
  one row of it, as ↓ does in Insert mode and with Vim off. With a count or an operator (`3j`, `dj`) they are lines,
  and `gj`/`gk` are rows however many. Before, `j` crossed all of a line's rows at once, `k` on the page's first
  line walked them (it was the editor's ↑) and `j` on its last line did nothing.
- **⌃ keys are swallowed in Normal mode.** Only Ctrl-R, Ctrl-D and Ctrl-U mean something; ⌃A, ⌃E, ⌃K and the rest
  are taken and dropped (`crates/pile-vim/src/lib.rs:460-471`), so the Mac's Emacs keys work only in Insert mode.

## 2. Where a person without Vim loses something (or nothing)

| What | With Vim | Without Vim | Lost without Vim |
|---|---|---|---|
| Open a file, search all text, today, new note, page history, ask, files, outline | `Space Space`, `Space /`, `Space t`, `Space n`, `Space h`, `Space a`, `Space e`, `Space o` (`crates/pile-vim/src/lib.rs:125-135`) | ⌘P, ⌘⇧F, ⌘T, ⌘N, ⌘⇧H, ⌘L, ⌃⌘1, ⌃⌘2 and the Go and View menus (`crates/pile/src/lib.rs:146-195`, `:483-500`) | Nothing. Vim's are one-handed and without a chord, and `Space a` works on a Visual selection as ⌘L does on a selection. |
| **Find in the page** | `/ ? n N * #` | No ⌘F: the find bar is planned, not built (`docs/PLAN-editor.md:1398`; `docs/research/editor-core/e7/modes-find.md:725-727`). ⌘⇧F lists matching lines across the folder and opens a hit at its line (`crates/pile/src/quick_open.rs:5-7`, `:16-17`). | **Yes, the largest gap.** |
| **Follow a link from the keyboard** | `gd`, `gD` (`crates/pile-vim/src/lib.rs:418-423`) | ⌘-click, ⌘⇧-click, right-click → Open Link (`crates/pile/src/pad/context.rs:38-44`). `OpenLink` has no key (`crates/pile/src/lib.rs:103-105`, `:145-221`). Obsidian binds "Follow link under cursor" to ⌥↩ (its `app.js` 1.14.5, `editor:follow-link`). | **Yes**, for anyone keeping their hands on the keys. |
| Go to line *N* | `:N`, `NG` | `pile path:line` from a terminal only | Small, for prose. |
| Move by word, line end, paragraph, page top/bottom, half a screen | `w b e`, `0 ^ $`, `{ }`, `gg G`, Ctrl-D/U | ⌥← ⌥→, ⌘← ⌘→ or ⌃A ⌃E, ⌥↑ ⌥↓, ⌘↑ ⌘↓, PgUp/PgDn (scroll only; the caret stays) (`crates/pile-editor/src/keymap.rs:14`, `:251-283`) | Little. No twin for `f`/`t`/`;`/`,`, `%` or counts. |
| Delete or change a word, to the line's end, a whole line, a paragraph | `dw db cw D dd dap ciw`, `.` to repeat | ⌥⌦ ⌥⌫, ⌃K, ⌘⌫, ⌘D to select a word (`crates/pile-editor/src/keymap.rs:299-304`, `:349`), double/triple click | Some: text objects (`ci"`, `di(`), `.`, `J`, `~`, counts. |
| Open a line below a list item | `o` continues the list (`crates/pile-vim/src/lib.rs:1185-1189`, `:1935-1975`) | End, ↩: Enter continues lists (`docs/PLAN-v0-core-flows.md:196`) | Nothing. |
| Nest and lift items | Tab, ⇧Tab in Normal and Visual mode | Tab, ⇧Tab | Nothing. |
| Copy, cut, paste, undo | `y d p`, `u` Ctrl-R (one Vim change at a time) | ⌘C ⌘X ⌘V, ⌘Z ⌘⇧Z; same system clipboard | Nothing. |
| Frontmatter | `k` on the first line opens it (`crates/pile-vim/src/lib.rs:621-631`) | ↑ | Nothing. |
| `[[` list, threads, history, images, context menu, source/focus/typewriter modes | Same; `[[` opens only in Insert mode (`crates/pile/src/pad/link_menu.rs:127-129`) | Same | Nothing. |
| Save, close | `:w`, `:q`, `:wq`, `:x` | Autosave, ⌘W | Nothing. |
| iPhone | No Vim | — | Nothing. |
| Planned | `gp`, `Space l` | ⌃⌘↑, ⌃⌘L (`docs/PLAN-stems.md:111-113`) | Nothing: planned with twins. |

What Vim users give up in return: Esc twice to leave a thread card from Insert mode (`crates/pile/src/pad/thread.rs:824-848`;
`docs/PLAN-threads.md:113`); the Mac's ⌃ keys in Normal mode (§1.3); `j` by line in long paragraphs; `jk` in Dutch
(§3.4).

**Verdict.** pile doesn't make anyone learn Vim. Two features are Vim-only today, find in the page and following a
link by keyboard, and both have a non-Vim plan or precedent. The rest of the leaning is on paper: the plans' key
tables put Vim keys beside the ⌘ keys (`docs/PLAN-v0-core-flows.md:319-321`, `:378-394`) and Help lists the Space
keys. That serves Sahil and costs others nothing, as long as nothing new ships Vim-first.

## 3. Measured: what pile's Vim does to someone who doesn't know it, and to someone who does

### 3.1 Every printable key in Normal mode

Caret on a word in the middle of a short list page, nothing searched, copied or found before:

| What the key does | Keys | Count |
|---|---|---|
| Edits at once | `x D J X ~` | 5 |
| Edits and starts writing | `o s C O S` | 5 |
| Starts writing | `a i A I` | 4 |
| Moves the caret | `b e h j k l v w B E G V W 0 $ ^ - + { }` | 20 |
| Waits for another key | `c d f g r t y F T 1-9 : < > / ?` Space | 24 |
| Nothing visible | `u` (nothing to undo here), `Y` (copies the line, replacing the clipboard), `# *` | 4 |
| Nothing here | `m n p q z H K L M N P Q R U Z` and 18 punctuation keys (`n N` act after a search, `p P` with anything on the clipboard, `; ,` after an `f`, `%` on a bracket) | 33 |

20 of the 26 lowercase letters act or start a command on their own; `u`, `n` and `p` act as soon as there is
something to undo, a search, or anything on the clipboard (there usually is); only `m`, `q` and `z` never do.
Since deletes go to the clipboard, a stray `x`, `s`, `dw` or `Y` replaces what ⌘C copied (measured: a copied URL
became `c` after one `x`).

### 3.2 A newcomer types into a page that opened in Normal mode

| Page before | Typed | Page after (▮ the caret) | Note |
|---|---|---|---|
| empty | `Hello world` | `⏎ world▮` | `o` opened a line; "Hell" was commands |
| empty | `buy bread` | `d▮` | `a` started writing on the last letter |
| empty | `Dinner with Asha at 8` | `nner with Asha at 8▮` | `D` then `i` |
| empty | `todo: fix the sink` | (empty) | `t`, `o`, `d`, then `:` opened the command line: the title bar shows `: fix the sink` |
| `… on Friday.` | `buy bread` | `… "the trip" edn Friday.` | `r` replaced the `o` of "on", `a` inserted `d` |
| `… on Friday.` | `Dinner with Asha at 8` | `… on Fridanner with Asha at 8y` | `D` deleted the `.`, the sentence went inside "Friday" |

Everything is undoable, but one ⌘Z takes back one Vim change (`crates/pile/src/pad.rs:2443-2456`), so a burst
like these needs several.

### 3.3 Prose typed in Normal mode

Each sentence typed from Normal mode at the end of a two-line page (my own text), caret on its last character:

| Corpus | Sentences | Rewrote existing text before Insert mode | …within the first word | Bytes rewritten per page hit | A Space key fired | Keys before Insert mode (median, p90) |
|---|---|---|---|---|---|---|
| *Pride and Prejudice*, first 500 sentences of 4+ words | 500 | **231 (46 %)** | 34 (7 %) | 8.4 | **42 (8 %)** | 2, 10 |
| Neovim's tutor, plain prose lines | 62 | 36 (58 %) | 9 (15 %) | 5.6 | 10 (16 %) | 3, 9 |

Every sentence reached Insert mode within 31 keys; what followed was typed as text, missing its first letters and
often in the wrong place. A Space key would have opened the picker, Ask, Today, a new note, history or the sidebar.
The probe's clipboard was empty, so `p` and `P` pasted nothing; with something copied, more sentences would change
the page [INFERENCE].

### 3.4 `jk` outside English

| Text | Words | Words containing `jk` |
|---|---|---|
| *Pride and Prejudice* (Project Gutenberg 1342) | 128,569 | 0 |
| `/usr/share/dict/words` | 235,976 | 1 ("satlijk") |
| Three nl.wikipedia articles (Nederland, Amsterdam, Geschiedenis van Nederland) | 43,566 | **917 (21 per 1,000)**: belangrijke, Frankrijk, rijk, uiteindelijk, mogelijk… |

Dutch adjectives in *-lijk* are a whole class ([Wiktionary](https://en.wiktionary.org/wiki/Category:Dutch_terms_suffixed_with_-lijk)).
Typed at speed with Vim on, `Het is natuurlijk niet zo erg.` leaves Insert mode at the `k`, and the space and `n`
that follow are `Space n`, which opens the new-note picker [INFERENCE: the picker then takes the rest of the
typing]. Without a window, the probe's page ends `Het is natuurlet zo erg.i`: `i` of "niet" started Insert mode
before the stranded `i` of "natuurli".

### 3.5 What tutorials teach that pile's Vim lacks

The 33 lessons of chapter 1 of Neovim's tutor (`/opt/homebrew/share/nvim/runtime/tutor/en/vim-01-beginner.tutor`;
Vim 9.1's has the same lessons, 7.2 and 7.3 swapped), each run through pile-vim on text where Vim's result is
known:

| Lessons | In pile |
|---|---|
| 1.1 hjkl, 1.3 `x`, 1.4 `i`, 1.5 `A`; 2.1-2.6 `dw d$ de 2w d2w dd 2dd`; 3.1-3.4 `p r ce c$`; 4.3 `%`; 6.1 `o O`; 6.2 `a e`; 6.4 `v y p yw` | As taught (18) |
| 1.2 `:q!` | Closes the window and **saves**: pile has no unsaved state to throw away |
| 1.6 `:wq` | Saves and closes the window; the shell part doesn't apply |
| 2.7 `u U` Ctrl-R | `u` and Ctrl-R yes; `U` does nothing |
| 4.1 Ctrl-G `G gg NG` | `G gg NG` yes; Ctrl-G does nothing |
| 4.2 `/ ? n N` Ctrl-O Ctrl-I | Search yes; no jump list |
| 4.4 `:s`; 5.1 `:!`; 5.2 `:w FILE`; 5.4 `:r FILE`; 6.5 `:set`; 7.1 `:help`; 7.2 completion | Do nothing, silently |
| 5.3 `v` … `:w FILE` | The letters run as commands: in the probe `vl:w part.md` **deleted the selection** (the `d` of "md") |
| 6.3 `R` (Replace mode); 7.3 vimrc | Not there |
| Chapter 2: registers (`"a`), the expression and numbered registers, marks (`ma`, `'a`) | Not there, and they fall through: `"ayyj"ap` starts Insert at `a` and types `yyj"ap`; `ma` does the same |

Also missing in the probe (most fall through to other commands, a few just do nothing): macros (`qa…q`, `@a`),
`gu gU g~` (`gUiw` types `w`), Ctrl-V, `H M L`, `ge`, `gi`, `gv`, `ZZ`, Ctrl-F/B, Ctrl-A, `:%s`, and the sentence
motions `( )` and objects `is as`, which are the prose ones. `>>` indents by two spaces, not a tab, which is right
for Markdown. Ex commands aside, the gaps that bite are the ones a Vim user types from habit: registers, marks,
macros, `gU`, `R`, `:s`.

## 4. The learning curve: the evidence, and how weak it is

### 4.1 Who uses Vim

- **Developers.** 2025 Stack Overflow survey, "which development environments … did you use regularly over the past
  year": of 26,143 answering, VS Code 75.9 %, **Vim 24.3 %**, **Neovim 14.0 %**
  ([survey](https://survey.stackoverflow.co/2025/technology), the data embedded in the page). "Used regularly"
  includes a quick edit over ssh; overlap between Vim and Neovim isn't given.
- **Vim inside other editors.** VSCodeVim: 9.2 M installs
  ([Marketplace](https://marketplace.visualstudio.com/items?itemName=vscodevim.vim)), against 50 M developers a
  month on Visual Studio and VS Code together
  ([Microsoft, 2025-05-15](https://devblogs.microsoft.com/blog/celebrating-50-million-developers-the-journey-of-visual-studio-and-visual-studio-code)).
  IdeaVim: 22.4 M downloads ([JetBrains API](https://plugins.jetbrains.com/api/plugins/164)). Installs are
  cumulative and counted per machine, so these are orders of magnitude, not shares.
- **Writers.** Typora has no Vim mode; the request is open since 2016
  ([typora-issues #187](https://github.com/typora/typora-issues/issues/187)). Obsidian ships Vim off (`vimMode:!1`
  in its 1.14.5 `app.js`), under Settings → Editor → Advanced ([help](https://obsidian.md/help/settings)), and
  publishes no usage figure. Its plugin downloads are the nearest proxy: Vimrc Support has 156,596 (rank 150 of
  9,479), Dataview 5.2 M, Excalidraw 8.7 M
  ([community-plugin-stats.json](https://raw.githubusercontent.com/obsidianmd/obsidian-releases/master/community-plugin-stats.json)).
- **First contact.** "How do I exit the Vim editor?" passed a million views in 2017: one in 20,000 question visits,
  about 80 people an hour at weekday peaks, mostly people dropped into Vim by another tool
  ([Stack Overflow blog](https://stackoverflow.blog/2017/05/23/stack-overflow-helping-one-million-developers-exit-vim/)).

### 4.2 Tutorials and games

- **vimtutor**: "The approximate time required to complete the tutor is 30 minutes"
  ([tutor1](https://github.com/vim/vim/blob/master/runtime/tutor/tutor1)). Vim 9.1 on this Mac ships the newer
  interactive form: 998 + 194 lines (`/usr/share/vim/vim91/tutor/en/`). Neovim's `:Tutor`: 1,018 + 288 lines, and
  it checks itself: "When there is a ✗ sign at the left, you will be required to modify text. Once you have done the
  changes correctly, the ✗ sign at the left will change to ✓"
  (`/opt/homebrew/share/nvim/runtime/tutor/en/vim-01-beginner.tutor:27-29`), from expected lines kept beside it
  (`vim-01-beginner.tutor.json`).
- **Helix's tutor**: 1,543 lines in 69 sections, plain text without checks
  (`/opt/homebrew/Cellar/helix/25.07.1/libexec/runtime/tutor`).
- **Vim Adventures**: a game, "more than 60 commands and motions … through 13 levels"; the full game is $35 for
  six months ([vim-adventures.com](https://vim-adventures.com/)).
- **Completion rates**: I found none published for any of these.
- **How long**: only anecdotes. "You can learn to use vim in 30 minutes"
  ([thoughtbot](https://thoughtbot.com/blog/the-vim-learning-curve-is-a-myth)); a week to productive, with "a few
  days floundering around" ([Janetakis](https://nickjanetakis.com/blog/getting-productive-with-vim-in-a-week-without-hating-it)).

### 4.3 Studies

- **Mode errors** (Sellen, Kurtenbach, Buxton 1992, *Human-Computer Interaction* 7(2); [text](http://billbuxton.com/ModeErrors.html)).
  A vi-style editor, 12 vi experts and 12 people who had never used vi. Showing the mode (the whole screen dark pink
  in insert mode) **significantly reduced mode errors for both groups** but explained only 4-5 % of the variance;
  holding a foot pedal to stay in insert mode explained 11-16 % and was faster. Experts made more mode errors than
  novices (not significant). 8 of 11 novices preferred the pedal. Their conclusion: modes the user holds prevent
  errors better than modes the system holds. In 1992 vi had "no explicit mode indicator".
- **Learning keys** (Grossman, Dragicevic, Balakrishnan, CHI 2007; [PDF](http://www.dgp.toronto.edu/~tovi/papers/chi%202007%20hotkeys.pdf)).
  42 people, an artificial command task. Speaking the hotkey after a menu pick (66.6 % hotkey use) or disabling the
  menu (72.8 %) more than doubled hotkey use over the plain menu (28.9 %). In the pilot, a flashing or following
  visual reminder **didn't help and was disliked**. Half the control group (7 of 14) never tried a hotkey. The
  better techniques were slower in the first block, the authors' reason why people don't switch on their own.
- **Shown keys aren't learned keys** (Lane et al. 2005, *IJHCI* 18(2); [PDF](https://www.ruf.rice.edu/~lane/papers/hidden_costs.pdf)).
  251 experienced Word users rarely used keyboard shortcuts though the menus showed them and they were the fastest
  method.
- **Showing keys while a modifier is held** (ExposeHK, Malacria et al., CHI 2013;
  [ACM](https://dl.acm.org/doi/10.1145/2470654.2470735)): "participants used more hotkeys, and used them more
  often, with ExposeHK than with other techniques". The nearest study to a which-key card.
- **Keyboard against mouse.** Card, English and Burr (1978) found the mouse fastest for selecting text on screen,
  ahead of step keys and text keys ([abstract](https://psycnet.apa.org/record/1980-02298-001)). The widely quoted
  Apple claim that "the stopwatch consistently proves mousing is faster"
  ([AskTog](https://www.asktog.com/TOI/toi06KeyboardVMouse1.html)) cites no experiment;
  [Dan Luu](https://danluu.com/keyboard-v-mouse/) timed tasks both ways and found it depends on the task. Claims
  that hjkl is faster are anecdote too.

### 4.4 How other editors default and teach

| Editor | Vim by default | How it's offered | Mode shown | Teaching built in |
|---|---|---|---|---|
| Vim, Neovim | Modal | — | Insert and Visual on the last line, Normal blank (`options.txt:7880-7883`) | tutor, ✓/✗ checks |
| Helix, Kakoune | Modal, select first, then act | — | Helix: `NOR` `INS` `SEL` ([editor](https://docs.helix-editor.com/editor.html)) | Info boxes on by default: Helix `auto-info = true`; Kakoune `autoinfo` `command\|onkey` ([options](https://github.com/mawww/kakoune/blob/master/doc/pages/options.asciidoc)). Helix tutor |
| Zed | Off (`"vim_mode": false`) | A checkbox on the welcome screen ([docs](https://zed.dev/docs/vim)); `default_mode` can be `insert` | NORMAL, INSERT, VISUAL in the status bar, coloured per mode (`crates/vim/src/mode_indicator.rs`) | which-key popup **off** by default, 1,000 ms; pending keys shown ([default.json](https://github.com/zed-industries/zed/blob/main/assets/settings/default.json)) |
| Obsidian | Off | Settings → Editor → Advanced | The block cursor; a status needs a plugin (Vim Mode Status, 1,375 downloads; Vimrc Support's mode display) [INFERENCE that the built-in shows none] | None |
| Sublime Text | Vintage ships disabled | Edit `ignored_packages` | "INSERT MODE" in the status bar; **starts in Insert mode** by default ([docs](https://www.sublimetext.com/docs/vintage.html)) | None |
| VS Code | None | Extension | Extension's | None |
| Emacs (not modal) | — | — | — | `which-key` built in since 30.1: after `C-x` "and wait for one second" it lists what follows ([NEWS](https://www.gnu.org/software/emacs/news/NEWS.30.1)) |
| Typora | None | — | — | — |
| **pile** | Off | pile → Vim Keys; Settings | Block caret; `VISUAL` and pending keys in the title bar | Help lists the 8 Space keys |

Neovim plugins show the range of in-place teaching: which-key.nvim lists what can follow a pending key after
200 ms (7,322 stars; [README](https://github.com/folke/which-key.nvim)); hardtime.nvim blocks a key pressed more
than 3 times within 1 s, disables the mouse and suggests better motions, by default
([README](https://github.com/m4xshen/hardtime.nvim)); precognition.nvim draws where `w b e ^ $` would land, in the
line ([README](https://github.com/tris203/precognition.nvim)).

### 4.5 What it adds up to

- Nobody knows how long Vim takes to learn. The basics fit in half an hour of tutor; the anecdotes run from "use it
  in 30 minutes" to "productive in a week", and comfort is unmeasured.
- Mode errors are the cost that's documented, and they don't go away with expertise. Showing the mode helps a
  little; a mode the person holds helps more. On the Mac, ⌥ and ⌘ motions are exactly that kind of held mode.
- Showing a key beside a command doesn't teach it. What moved people in studies was attention at the moment of
  use (spoken keys, keys shown while a modifier is held) or making the slow way unavailable.
- pile's likely users are writers. In writing apps Vim is off, buried, or absent. Vim belongs in pile for people
  like Sahil; it shouldn't be a step anyone else has to climb.

## 5. Teaching approaches, judged

Criteria, from how the page teaches Markdown: **in place** (taught where the key is used, not in a manual);
**quiet** (nothing appears while writing, nothing moves the text, nothing for someone who already knows);
**true** (generated from pile-vim, so it can't promise a key pile lacks, as `shortcuts.rs:1-5` reads the keymap);
**evidence**; **cost**.

| # | Option | Judgement |
|---|---|---|
| 1 | **Name the mode** in the title bar's right, where `VISUAL` already shows | **Yes.** Sellen: showing the mode cuts errors for novices and experts. Wording: the state that surprises a writer is Normal (Insert looks like pile without Vim), so label Normal. Vim's words, so tutorials and the cheat sheet match, plus a plain half while learning: `NORMAL · i to write`; later `NORMAL`, muted. Insert shows nothing. Zed and Helix label every mode; Vim labels all but Normal. |
| 2 | **Say what Vim keys are** the first time they're turned on, as Focus Mode does (`lib.rs:370-399`) | **Yes.** One line: "Vim keys: the block caret means keys are commands. i writes, Esc stops, pile → Vim Keys turns them off." Costs a flag in settings. |
| 3 | **which-key card** after a pause with a key pending (Space, `g`, `d c y > <`, `f t F T`, `r`, `i`/`a` after an operator) | **Yes, on whenever Vim is on.** Fluent hands never pause, so they never see it; the Space keys are pile's own, so even Vim users need them. Rows show the ⌘ twin, so it teaches both. Delay 1 s, as Emacs, Zed and Vim's `timeoutlen` (which-key.nvim uses 200 ms). Evidence: ExposeHK. Needs pile-vim to publish its command table (it already does for Space, `LEADER_KEYS`). |
| 4 | A card after any pause in Normal mode, nothing pending | **No.** Normal mode is also where one reads; a card each time one stops to think is noise. The mode label and the rescue notice (6) cover the newcomer. |
| 5 | **Refuse unsupported commands by name** (`"x`, `m`, `'`, `` ` ``, `q`, `@`, `R`, `U`, `gu gU g~`, Ctrl-V, `H M L`, `( )`, `ZZ`, `:s`) | **Yes.** Today their letters run as other commands (§3.5). Swallow the keys and show "registers aren't in pile's Vim" in the title bar for a few seconds. Cheaper than building them, and it serves the people most likely to turn Vim on. |
| 6 | **Rescue notice**: a burst at typing speed in Normal mode that edits, cancels or fires a Space key, then lands in Insert mode | **Yes.** Measured: 46 % of sentences typed in Normal mode change the page. One line under the title bar (pile's notice, `pad.rs:95-112`): "Those keys ran as Vim commands. ⌘Z puts the page back.", with the burst made one undo step (the pad already holds undo groups, `pad.rs:2254-2267`). The heuristic must be tuned against fluent typing: a fluent `ciw` is fast too. No editor I found does this. |
| 7 | Flash what an operator took (`y`, `d`, `c`) | **Yes, small.** Today `yiw` changes nothing visible. Zed flashes yanks for 200 ms by default (`highlight_on_yank_duration`, [docs](https://zed.dev/docs/vim)). |
| 8 | **"Next time" hints** when arrows or the mouse do what a motion does ("→ ×6 · next time: w") | **Opt-in, off by default.** The evidence for passive visual reminders is weak (Grossman's pilot; Lane). Make it rare (one per pattern per day), in the title bar, never in the text, and for Mac keys too ("⌥→ jumps a word"), since those are pile's held-mode motions. |
| 9 | precognition-style marks in the line | **No** on real pages: they draw letters that aren't in the file. Possible inside the Learn page. |
| 10 | Blocking repeated keys (hardtime) | **No** on real pages. It works in the lab (Grossman's disabled menus), but it stops a writer mid-sentence to drill them. Inside the Learn page an exercise can ask for a key and check it was used: the same cost-based idea, confined to practice. |
| 11 | Audio (Grossman's best feedback) | **No.** pile is silent, people write in shared places, and the key can be shown at the moment instead (3). |
| 12 | A held mode (Sellen's pedal, Raskin's quasimode) | **Not for Vim.** It isn't Vim, so Vim users wouldn't use it. For everyone else the Mac's ⌥/⌘ motions already are this. |
| 13 | **A Learn page** written as a pile page, practice on its own text, checks itself | **Yes.** Neovim's tutor shows it works and how (✓/✗ from expected lines kept beside the page). Lessons of a few minutes each. Every exercise is also a writing session (`start`, keys, expected bytes; `sessions.rs:14-35`), so a change to pile-vim that breaks a lesson fails a test. §6.4. |
| 14 | **Help → Vim**, a cheat sheet from the same table | **Yes.** Today Help has only the Space keys. Sections: moving, changing, objects, finding, pile's own (Space, `gd`, Tab), and "not in pile's Vim". Reference, not teaching (Lane), so it's cheap and secondary. |
| 15 | **Counts of what you used** | **Yes, local.** Beside each row in Help → Vim: used this week. Shows what's next to learn, and is the measurement in §7. Counts of keys, never text; kept in `.pile/`, never sent (`docs/PLAN-roadmap.md:57`: "No account, no telemetry"). |
| 16 | A first-week order (hjkl → w/b → operators → text objects) | **Yes, as the Learn page's order, never pushed** — but not hjkl first. Arrows already work in Normal mode (`lib.rs:473-476`, by row, as `j` and `k` since 2026-11-20), so for prose hjkl is the least useful first step. §6.5. |
| 17 | Vim on by default | **No.** Writers' apps don't, §3.2-3.3 is what a newcomer would meet, and the iPhone has none. |
| 18 | Ask at first launch (Zed's checkbox) | **No.** It puts jargon in front of every writer to serve a minority who'll look for it anyway. Settings and the offer (19) reach them. |
| 19 | **Offer it once** to someone who shows Vim habits with it off | **Yes.** Signals: `:w`/`:wq` then Return typed as text; Esc followed within a second by `dd`, `:w`, `jk`, `jj` or `hjkl`. Measured: none of `:w`, `jk`, `jj` occurs in 128,569 words of English prose; `jk` alone is useless in Dutch (§3.4). A line under the title bar, once, remembered like `focus_explained`. |
| 20 | Pages open in Insert mode, as an option or while learning (Sublime's default, Zed's `default_mode`) | **Ask Sahil.** It removes most of §3.2. It changes his chosen behaviour (`PLAN-v0-core-flows.md:237`), so at most a setting, on while learning. |
| 21 | `j`/`k` by displayed row (what `gj`/`gk` do) | **Decided, Sahil 2026-11-20: yes.** For wrapped prose it's what a newcomer expects, and it's what his own Neovim does (LazyVim's `j` and `k` are `gj` and `gk` without a count); only his Obsidian vimrc didn't remap it. A count or an operator keeps them linewise (`3j`, `dj`). |
| 22 | Selection first, as Helix and Kakoune | **No.** It would change every key Sahil and Vim users know. Visual mode gives the same "see it, then act" inside Vim: the Learn page can teach `v` + motion + `d` early. |
| 23 | Point to vimtutor or Vim Adventures | **Yes, with a warning**: they teach `U`, `:s`, `R`, registers and marks, which pile lacks (§3.5). |
| 24 | The agent as tutor ("how do I delete a paragraph?") | **Later.** Once the built-in `pile` skill exists (`docs/PLAN-roadmap.md:126-127`), generated from the same table, so it never suggests a key pile lacks. Needs an agent set up. |

## 6. Recommendation

### 6.1 How much pile should lean on Vim

- **Keep Vim off by default, Mac only, never required.** Close the two gaps so that's true: the ⌘F find bar
  (already planned, E7) and a key and menu item for Open Link (Obsidian uses ⌥↩). Every new Vim key ships with a
  Mac key and a menu item, as `docs/PLAN-stems.md` already does.
- **Offer it**, never ask: once on Vim habits (19 above), and in Settings with one line under the toggle.
- **Make the subset honest for Vim users**: refuse what's missing by name; let `jk` be turned off, and `jj` chosen.

### 6.2 What to teach in the app, in build order

1. Explain once on turning on, and the mode label (§6.3 A). Small; the most safety for the least.
2. Refuse unsupported commands by name. Small.
3. The which-key card, generated from a command table pile-vim publishes (§6.3 B, C).
4. Help → Vim from the same table, with local counts.
5. The rescue notice (§6.3 D), tuned on fluent typing first.
6. The Learn page (§6.4).
7. Later: opt-in hints (§6.3 E) for Vim and Mac keys; the flash on yank any time.

### 6.3 Mock: where hints appear

All of it lives where pile already speaks: the title bar's right side (pending keys and `VISUAL` today) and the
one-line notice under the title bar. Nothing is drawn in the text.

**A. Normal mode while learning** (the plain half goes after, say, twenty times into Insert mode and back):

```text
 ●  ●  ●                     Monday, 26 October 2026                  NORMAL · i to write
─────────────────────────────────────────────────────────────────────────────────────────
     Long day at work, then a walk by the river.
     The light was good and I thought about the trip agai█
```

**B. Space pressed, then a one-second pause.** Each row shows its ⌘ twin, so the card teaches both:

```text
 ●  ●  ●                     Monday, 26 October 2026                               NORMAL ␣
─────────────────────────────────────────────────────────────────────────────────────────
     Long day at work, then a walk by the river.            ┌ Space, then ──────────────┐
     The light was good and I thought about the trip agai█  │ ␣   open a file       ⌘P  │
                                                            │ /   search all text   ⌘⇧F │
                                                            │ t   today             ⌘T  │
                                                            │ n   new note          ⌘N  │
                                                            │ a   ask about this    ⌘L  │
                                                            │ h   page history      ⌘⇧H │
                                                            │ e   files             ⌃⌘1 │
                                                            │ o   outline           ⌃⌘2 │
                                                            └───────────────────────────┘
```

**C. An operator pending.** Motions on the left, objects on the right, Esc always last:

```text
                                                       NORMAL d
                                    ┌ d deletes, then ─────────────────────────┐
                                    │ w   to the next word    iw  the word     │
                                    │ e   to the word's end   ip  the paragraph│
                                    │ $   to the line's end   i"  inside "…"   │
                                    │ }   to paragraph's end  i(  inside (…)   │
                                    │ d   the whole line      Esc never mind   │
                                    └──────────────────────────────────────────┘
```

**D. After a burst that ran as commands** (pile's notice line; one ⌘Z takes back the burst):

```text
 ●  ●  ●                     Monday, 26 October 2026
─────────────────────────────────────────────────────────────────────────────────────────
  Those keys ran as Vim commands (the block caret is Normal mode). ⌘Z puts the page back.
```

**E. Opt-in hint**, a few seconds in the title bar, at most once per pattern per day:

```text
                                                         → ×6 · next time: w
                                                         → ×6 · ⌥→ jumps a word      (Vim off)
```

**F. The offer**, once, with Vim off, after `:w` then Return typed as text:

```text
  Typing Vim keys? pile has them: pile → Vim Keys.
```

**G. Refused command**, a few seconds in the title bar where the pending keys were:

```text
                                                     "a — registers aren't in pile's Vim
```

### 6.4 The Learn page

A Markdown page opened from Help → Learn Vim Keys…, readable in any app, written like the rest of pile's text.
pile keeps the expected result of each exercise beside the page (Neovim's model, `.tutor` + `.tutor.json`) and
draws a ✓ in the margin, where thread dots and line ages go, when an exercise's line reads as asked. Each
exercise is also a `vim: normal` writing session in the test suite. A sketch of lesson 1:

```markdown
# Vim keys in pile

The caret is a **block** when keys are commands (Normal mode) and a **thin line** when they type
(Insert mode). Each exercise checks itself: a ✓ appears beside it when the line reads as asked.
⌘Z always works, and nothing here touches your notes.

## 1. Write, stop, undo (3 minutes)

`i` writes before the block, `a` after it, `A` at the line's end, `o` on a new line below.
`Esc`, or `jk` typed quickly, stops writing. `u` undoes one change.

> Put the caret on the next line. Press `A`, type " and the sea", press `Esc`.

The light was good

> On "bread", press `o`, write "eggs", press `Esc`. The list goes on by itself.

- milk
- bread
```

Where it lives is a question (§8): a page pile keeps outside the pile and resets each time (Neovim's tutor:
"changes won't be saved"), or a real note.

### 6.5 First week, in the Learn page's order

Each lesson a few minutes; none pushed; the counts in Help → Vim show which you've used.

| Lesson | Keys | Why first, for prose | Mac twin (for the same page without Vim) |
|---|---|---|---|
| 1 Write, stop, undo | `i a A o`, Esc / `jk`, `u`; arrows and ⌘ keys still work | Without these, nothing else is safe | — |
| 2 Move by words and paragraphs | `w b e`, `0 $`, `{ }`, `gg G`; why `j` jumps a paragraph | Prose moves by words and paragraphs, not columns | ⌥← ⌥→, ⌘← ⌘→, ⌥↑ ⌥↓, ⌘↑ ⌘↓ |
| 3 See, then act | `v` + motion, then `d y c`; `V` for lines | Visual first is Helix's lesson inside Vim | ⇧ + the same keys |
| 4 Change and repeat | `x`, `dw`, `cw`, `ciw`, `dd`, `.` | Revising is most of editing | ⌥⌫, ⌘D then type |
| 5 Find | `/ ? n N *`, `f t ; ,` | Getting somewhere without counting | ⌘⇧F, then ⌘F once built |
| 6 Paragraphs and quotes | `dap cip yap`, `ci" di(`, `p P` (the system clipboard) | Whole thoughts at once | Triple click |
| 7 pile's own | Space keys, `gd gD`, Tab ⇧Tab on items, counts, `J`, `~` | What no other Vim has | §2's ⌘ keys |

### 6.6 Where to send someone learning Vim (added 2026-10-26)

Until pile teaches Vim itself (the Learn page waits on Sahil), Settings → Vim keys can point to one outside
resource. Judged against what pile's Vim has (§1.3, §2) and refuses by name (`MISSING`, `MISSING_EX` in
`crates/pile-vim/src/lib.rs`):

| Resource | What it is | What of it works in pile | Verdict |
|---|---|---|---|
| [openvim.com](https://www.openvim.com/) | An interactive tutorial in the browser, free, no install: 18 short lessons, each with text to try the key on (`js/tutorial/sections.js`) | 16 of 18 as taught: modes, `hjkl`, `w e b`, counts, `f F`, `%`, `0 $`, `* #`, `gg G`, `/ n N`, `x X`, `r`, `o O`, `d` with motions, `.`, `v`. `3iYes` types `Yes` once (pile has no count on `i`); Ctrl-V is refused by name. Its last page names `:q!`, which pile refuses with why | **Recommend, first.** Every lesson is something pile has, it takes minutes [INFERENCE: 18 short screens], and nothing to install |
| vimtutor (`vimtutor` in Terminal; Vim 9.1 ships with macOS) | 7 lessons in chapter 1, ~30 minutes, checks itself (✓/✗ beside each exercise, `vim-01-beginner.tutor.json`) | 18 of 33 lessons as taught, 5 partly (§3.5). What pile lacks (`U`, `:s`, `:!`, `:w FILE`, `:r`, `R`, `:set`, `:help`, chapter 2's registers and marks) is now refused by name instead of running as other keys | **Recommend, second**, for whoever wants more: it's already on every Mac. Lessons 1–3 and 6 are the ones that carry over |
| Neovim's `:Tutor` | The same lessons, self-checking | The same as vimtutor | Needs Neovim installed: vimtutor is the same thing already there |
| [Vim Adventures](https://vim-adventures.com/) | A game, 13 levels; the full game is $35 for six months | Its early levels are motions, which pile has | No: paid, and a game is a detour for a writer |
| *Practical Vim* (Drew Neil, Pragmatic Bookshelf) | A book of tips for people past the basics | Heavy on registers, macros, Ex commands and `:s`, which pile refuses | No: paid, and mostly what pile lacks |
| The Vim user manual (`:help user-manual`) | 36 chapters inside Vim (`usr_*.txt` in Vim 9.1) | Chapters 1–4 match; the rest is Vim-the-program | No: long, and read inside Vim, not pile |
| [Learn Vim (the Smart Way)](https://learnvim.irian.to/) | A free online book, 30 chapters | Ch 4 (Vim grammar: operator + motion or text object), 5, 6, 7, 10, 11 match pile; the rest (buffers, registers, macros, `:g`, folds, Vimscript) doesn't | Good for "why `ciw` works", but 6 of 30 chapters; not the first link |
| Helix's tutor | Helix's own, plain text | Teaches selection first (`w` selects, then `d`), the opposite of Vim's verb-then-motion | No: it trains the order pile's Vim doesn't use |

What Settings → Vim keys would show, one line under the toggle:

> New to Vim keys? [openvim.com](https://www.openvim.com/) teaches the ones pile has in a few minutes; after that,
> `vimtutor` in Terminal goes further.

No Help page for now (Sahil wants to think more on that); the Learn page (§6.4) would replace the link.

Built 2026-10-27 with the Settings redesign: Settings → Editor keeps the Vim keys toggle with a **See the keys**
link, which opens Help → Keyboard Shortcuts at its **Vim** section: what pile's Vim does, generated from pile-vim's
own tables (`pile_vim::COMMANDS`, checked by a test that types each one; `LEADER_KEYS`) and the writer's escape
(`jk` from `~/.vimrc`), with the openvim.com line above as its one link to learn from.

## 7. Measurement plan

pile has no telemetry and shouldn't get any for this (`docs/PLAN-roadmap.md:57`). So:

- **Baselines now.** The probe's numbers (§3) and one round of sessions before anything is built.
- **Sessions.** Three groups of two or three: (A) writes daily, never used Vim; (B) has tried Vim once;
  (C) fluent in Vim, new to pile. A scratch pile (`PILE_DIR` under `/tmp`, `PILE_SYNC_ACCOUNT=headful-scratch`,
  `target/release/pile`), 30 minutes: find Vim keys (or not), do lessons 1-2, write a short entry, then revise it to
  a list of asks. Watch: time to the first intended edit with Vim on; bursts that ran as commands, and how many were
  recovered without help; whether they find Esc and `i`; the words they use ("stuck", "where did it go"); whether
  they leave Vim on; for (C), every command they reach for that pile lacks.
- **Counts on the device**, shown in Help → Vim, never sent, copyable into feedback (or said to the agent, which
  appends to `agent/feedback.md`, `crates/pile-agent/src/tools.rs:1-2`). Per week: time in Normal and Insert mode;
  bursts noticed and undone within 10 s; cards shown, and keys chosen while a card was up; hints shown, and the
  hinted key used within a day; each command's count; lesson checks passed; Vim turned off within a day of turning
  it on.
- **Tests.** Every Learn-page exercise is a `vim:` writing session; one test that the which-key rows, the cheat
  sheet and the refusals all come from pile-vim's table and cover every key `Vim::key` takes, as
  `shortcuts.rs` reads the keymap; the §3.3 probe as a regression test for the rescue notice (it should fire on
  most of the 231 sentences and on none of the fluent sessions).
- **Targets** (proposals to argue with):
  - 4 of 5 group-A testers finish lesson 1 in 5 minutes or less.
  - No tester ends a session with a change they didn't make and couldn't take back with one ⌘Z.
  - Bursts per hour of Normal mode halve from a volunteer's first week to the second.
  - After a week, at least half of Space uses come before the card would show: the key is known.
  - Group C meets zero silent fall-throughs.
  - Someone with Vim off sees no Vim at all, except the one offer, and only after a Vim habit.

## 8. Questions for Sahil

1. Pages open in Normal mode today. For someone learning, should they open in Insert (Sublime's default), or in
   the mode you left?
2. The mode label: `NORMAL` always (Zed, Helix), only while learning, or never for you? Vim's words, or plain ones
   ("commands", "writing")?
3. `jk`: keep it always on, make it a setting, offer `jj`? It breaks typing Dutch (21 words in 1,000).
4. `j`/`k` by line or by displayed row, at least while learning?
5. Unsupported commands: refuse them by name (recommended), or build registers, marks, macros, `R`, `gU`, `:s`?
   Which do you reach for that pile lacks?
6. The Learn page: a page pile keeps outside the pile and resets, or a real note in it?
7. May pile count which Vim keys you use (never text), locally, and show them in Help → Vim?
8. May pile watch for Vim habits while Vim is off (`:w` then Return, Esc then `dd`) to offer it once?
9. The two Vim-only features, find in the page and following a link by keyboard: how soon, and which key for Open
   Link (⌥↩, as Obsidian)?
10. As the builder: which of your habits does pile's Vim depend on that a tutorial shouldn't teach, because pile
    lacks them or does them differently (`:q!` saves)?

## Sources (outside, checked 2026-10-26)

- Stack Overflow Developer Survey 2025, Technology → Dev IDEs: https://survey.stackoverflow.co/2025/technology
- Stack Overflow blog, 2017-05-23, "Helping One Million Developers Exit Vim": https://stackoverflow.blog/2017/05/23/stack-overflow-helping-one-million-developers-exit-vim/
- VSCodeVim on the VS Code Marketplace: https://marketplace.visualstudio.com/items?itemName=vscodevim.vim
- Microsoft, 50 million developers a month: https://devblogs.microsoft.com/blog/celebrating-50-million-developers-the-journey-of-visual-studio-and-visual-studio-code
- IdeaVim downloads: https://plugins.jetbrains.com/api/plugins/164
- Obsidian plugin downloads and descriptions: https://raw.githubusercontent.com/obsidianmd/obsidian-releases/master/community-plugin-stats.json, https://raw.githubusercontent.com/obsidianmd/obsidian-releases/master/community-plugins.json
- Obsidian settings: https://obsidian.md/help/settings; Vimrc Support: https://github.com/esm7/obsidian-vimrc-support; Obsidian 1.14.5 `app.js` on this Mac (`vimMode:!1`; `editor:follow-link` on Alt+Enter)
- Typora, "Enable use of vim bindings": https://github.com/typora/typora-issues/issues/187
- Zed: https://zed.dev/docs/vim, https://github.com/zed-industries/zed/blob/main/assets/settings/default.json, https://github.com/zed-industries/zed/blob/main/docs/src/reference/all-settings.md (Which-key Menu), https://github.com/zed-industries/zed/blob/main/crates/vim/src/mode_indicator.rs
- Helix: https://docs.helix-editor.com/editor.html; tutor in Helix 25.07.1 on this Mac
- Kakoune options: https://github.com/mawww/kakoune/blob/master/doc/pages/options.asciidoc
- Sublime Text Vintage: https://www.sublimetext.com/docs/vintage.html
- Emacs 30.1 NEWS: https://www.gnu.org/software/emacs/news/NEWS.30.1
- which-key.nvim: https://github.com/folke/which-key.nvim; hardtime.nvim: https://github.com/m4xshen/hardtime.nvim; precognition.nvim: https://github.com/tris203/precognition.nvim
- vimtutor: https://github.com/vim/vim/blob/master/runtime/tutor/tutor1; Vim 9.1 and Neovim 0.12.6 tutors and `options.txt` on this Mac
- Vim Adventures: https://vim-adventures.com/
- thoughtbot, "The Vim Learning Curve is a Myth": https://thoughtbot.com/blog/the-vim-learning-curve-is-a-myth; Nick Janetakis: https://nickjanetakis.com/blog/getting-productive-with-vim-in-a-week-without-hating-it
- Sellen, Kurtenbach, Buxton 1992: http://billbuxton.com/ModeErrors.html
- Grossman, Dragicevic, Balakrishnan 2007: http://www.dgp.toronto.edu/~tovi/papers/chi%202007%20hotkeys.pdf
- Lane, Napier, Peres, Sándor 2005: https://www.ruf.rice.edu/~lane/papers/hidden_costs.pdf
- Malacria et al. 2013, ExposeHK: https://dl.acm.org/doi/10.1145/2470654.2470735
- Card, English, Burr 1978: https://psycnet.apa.org/record/1980-02298-001
- AskTog, "Keyboard vs. The Mouse": https://www.asktog.com/TOI/toi06KeyboardVMouse1.html; Dan Luu: https://danluu.com/keyboard-v-mouse/
- Corpora: https://www.gutenberg.org/cache/epub/1342/pg1342.txt; nl.wikipedia via `api.php?action=query&prop=extracts` for Nederland, Amsterdam, Geschiedenis van Nederland; Wiktionary: https://en.wiktionary.org/wiki/Category:Dutch_terms_suffixed_with_-lijk
