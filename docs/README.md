# pile docs

Start at **`PLAN-roadmap.md`**: what pile is (write, read and work with an agent, on files you own), what pile builds
versus what people build with their agent, status, order and decisions. Then **`PLAN-sync.md`** (sync, next).
The `PLAN-v0-*` documents describe what v0 built.

| Doc | What |
|---|---|
| `PLAN-roadmap.md` | The product and its principles, what pile builds vs what people build, status, order, decisions, what's parked |
| `PLAN-v0-core-flows.md` | Write + Open any file: pile folder, page metadata, window model, editor, saving, ⌘P, open routes, keys, acceptance, build order |
| `PLAN-v0-edit-log.md` | The write-ahead edit log as built: line format, records, writer-thread durability, recovery, any-point reads, tests |
| `PLAN-v0-ask.md` | Ask (read-only agent): interaction, tools, engine, endpoints + privacy, threads, acceptance |
| `PLAN-v0-agent-platform.md` | Compatibility (skills, MCP, ACP slot), day-1 Seatbelt sandbox, concurrent threads and Delta-style workspaces |
| `PLAN-sync.md` | Sync: offline writing on every device merged by our own Eg-walker over pile's log; first principles, decisions, log v2, the engine, edits from outside pile, R2 as carrier, how we know it's right (oracles, layers, safety nets), order Sync 0–6 |
| `PLAN-threads.md` | Threads as built (T1–T3) and next |
| `PLAN-stems.md` | Links and stems off the day page |
| `PLAN-editor.md` | pile-editor: the Typora-model editor as two crates (`pile-markdown`, `pile-editor`): invariants, decisions with evidence, tranches E0–E7, risks, open questions |
| `PLAN-guarantees.md` | What never gets lost and how we know: the guarantees (crash, power loss, lost disk, pile's own bugs), where simulation, model checking and proofs go (log core, sync, merge), every tool judged, order. Parked until the editor work is mostly done |
| `reviews/` | Outside code reviews and the response to each finding (`review2-response.md`: verdict, change, test) |
| `SPIKES.md` | Spike answers and the perf baseline, Mac and iPhone (launch to typing, idle cost, keystroke frames, edit log); re-measure with `scripts/bench.sh` and `scripts/ios.sh bench`. `bench/budgets.json` and `bench/budgets-ios.json` hold tripwires, not targets |
| `../vendor/README.md` | Vendored gpui-kit, gpui-base and gpui-mobile: which patches and why, and how to upgrade |
| `archive/` | Rev 1–3 plans (agent, providers, skills/reminders, shell/bar, roadmap rev 3), parked material for later steps |

Research (dated snapshots with sources; plans cite them by section):

| File | What |
|---|---|
| `research/sharing.md` | Public link sharing, as built: what a share is (`p/<id>/` files), the id, rendering with the editor's parser, images stripped of metadata, links to shared and unshared notes, updating and unsharing, what's public, the words, the server interface |
| `research/migration.md` | Moving the journal from per-device bucket tokens onto pile's own server without losing anything: `pile check` (fingerprint, bucket list, compare), the safety nets, each step and what it writes, going back at each step, what can't be undone, the rehearsal on a copy and on 2,000 pages, what's missing |
| `research/delta-local.md` | Delta reverse-engineered on this Mac: per-thread clones, data layout, no sandbox, ACP/MCP in the binary |
| `research/agent-extensibility.md` | rmcp, MCP config formats across 9 clients, Agent Skills spec + dirs, ACP registry and Zed's dual architecture |
| `research/sandboxing.md` | Seatbelt status, Codex/Anthropic/Gemini profiles, Rust crates, bhatti/krucible numbers, clonefile, proxies |
| `research/notes-corpus.md` | Your real notes (Obsidian Second-Brain, Typora-era) counted; Typora's model |
| `research/liminal.md` | The Tauri/days attempt: what it built, what it planned, what carries over |
| `research/typora.md` | Typora 1.14 studied from its source, CSS, release notes and hands-on use: why it won, how each part works, what pile takes (details in `research/typora/`) |
| `research/block-editor.md` | Building a Typora-model block editor in GPUI: what exists in Rust (velotype, writ, …), why so few, what GPUI gives, component plan and estimate (details in `research/block-editor/`) |
| `research/editor-core/` | Evidence for `PLAN-editor.md`, read in source: CodeMirror 6 state and view, Zed's editor, markdown parsers (measured), ropes, segmentation vs AppKit, macOS key bindings, AccessKit; benchmark and AppKit probe sources |
| `research/threads.md` | Threads: Delta's model read fresh, agent edit review in Zed/Cursor/VS Code/Claude Code/Codex/GitHub/Docs, agents in notes apps and authorship, ACP's file-write reality, comment anchors that survive edits; decisions (details in `research/threads/`) |
| `research/extensibility.md` | How notes tools are extended and what people build with them (Obsidian, Logseq, Roam, Tana, org-mode, Raycast, Zed, VS Code, Claude Code, Codex; 100-case census); the daily note as a file inside a view (details in `research/extensibility/`) |
| `research/editor-crates.md` | Rust editor building blocks by layer; engines usable in GPUI; effort for live preview |
| `research/zorite-editor.md` | zorite-editor deep dive (Typora-style engine, for step 4) |
| `research/gpui-base.md` | gpui-base inventory: what it gives, what pile builds |
| `research/gpui-kit.md` | GPUI + gpui-kit stack facts, platform gaps, footprint |
| `research/awesome-gpui.md` | Every awesome-gpui entry; editors, launchers, agent UIs, testing |
| `research/delta.md` | Zed's Delta, every docs page (model for step 1) |
| `research/agent-engine.md` | zeroclaw, rig, Codex, goose, Zed crates; Ollama / LM Studio |
| `research/fx-paperoll-acp.md` | fx, paperoll, Agent Client Protocol |
| `research/old-pile-and-openrouter.md` | pile.quest post-mortem; OpenRouter privacy and OAuth |
| `research/mexit-sputlit.md` | Sputlit bar and Mexit editor, from the code |
| `research/quick-capture.md` | macOS capture mechanisms (feature removed; kept as facts) |
| `research/benchmarking.md` | How other projects measure launch and input latency, and what pile copies |
| `research/ui-placement.md` | Markdown in the right-click menu (marker rows by context, a Format menu, the iPhone's bar above the keyboard), a sidebar button in the title bar, an optional Recent + Folders tree; Sahil's pile measured by names and mtimes (for discussion) |
| `research/theming.md` | A look the agent can change: Typora, Obsidian (Style Settings), iA, Bear, Zed, VS Code and Arc compared; every element pile draws and what styles it; theme formats measured (CSS variables, a CSS subset, TOML), the agent's preview loop run end to end, an Arc-like pane; the bullets measured (for discussion) |
| `research/onboarding.md` | A stranger's first run of pile, walked on a clean scratch pile with screenshots: what they meet, where they stop (no ⌘F, hidden formatting keys, the agent's setup card, sync needing Cloudflare), what's reachable only by key, how other apps onboard, a welcome page written in pile, and how to find what the builder can't see (for discussion) |
| `research/teaching-vim.md` | Vim keys in pile: what a person without them loses (find in the page, following a link by keyboard), what pile-vim does to a newcomer and lacks for a Vim user (measured headless), the learning-curve evidence, teaching in place (mode label, which-key card, a Learn page that checks itself), when to offer Vim, a measurement plan (for discussion) |
| `research/agent-subscriptions.md` | Using a Claude or ChatGPT subscription for the agent: how oh-my-pi signs in and disguises Claude requests, Codex's and Claude Code's own auth, running them over ACP, what Anthropic and OpenAI allow (Sign in with ChatGPT; only the user's own Claude Code), options judged, measured on this Mac, a first version and the setup card (for discussion) |
