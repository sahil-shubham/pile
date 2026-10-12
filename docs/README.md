# pile docs

Start at **`PLAN-roadmap.md`** (what pile is, why the scope is cut, and what's built), then
**`PLAN-v0-core-flows.md`** (the two flows, down to keys and acceptance criteria, each marked built or planned).

| Doc | What |
|---|---|
| `PLAN-roadmap.md` | Product, status (built / next), v0 scope (Write, Open any file, Ask), the agent in v0, decisions, what's parked, order after v0 |
| `PLAN-v0-core-flows.md` | Write + Open any file: pile folder, page metadata, window model, editor, saving, ⌘P, open routes, keys, acceptance, build order |
| `PLAN-v0-edit-log.md` | The write-ahead edit log as built: line format, records, writer-thread durability, recovery, any-point reads, tests |
| `PLAN-v0-ask.md` | Ask (read-only agent): interaction, tools, engine, endpoints + privacy, threads, acceptance |
| `PLAN-v0-agent-platform.md` | Compatibility (skills, MCP, ACP slot), day-1 Seatbelt sandbox, concurrent threads and Delta-style workspaces |
| `PLAN-editor.md` | pile-editor: the Typora-model editor as two crates (`pile-markdown`, `pile-editor`): invariants, decisions with evidence, tranches E0–E7, risks, open questions |
| `SPIKES.md` | Spike answers and the perf baseline (launch to typing, idle cost, keystroke frames, edit log); re-measure with `scripts/bench.sh`. `bench/budgets.json` holds tripwires, not targets |
| `../vendor/README.md` | Vendored gpui-kit and gpui-base: which patches (precompiled Metal shaders, steady caret) and why |
| `archive/` | Rev 1–3 plans (agent, providers, skills/reminders, shell/bar, roadmap rev 3), parked material for later steps |

Research (dated snapshots with sources; plans cite them by section):

| File | What |
|---|---|
| `research/delta-local.md` | Delta reverse-engineered on this Mac: per-thread clones, data layout, no sandbox, ACP/MCP in the binary |
| `research/agent-extensibility.md` | rmcp, MCP config formats across 9 clients, Agent Skills spec + dirs, ACP registry and Zed's dual architecture |
| `research/sandboxing.md` | Seatbelt status, Codex/Anthropic/Gemini profiles, Rust crates, bhatti/krucible numbers, clonefile, proxies |
| `research/notes-corpus.md` | Your real notes (Obsidian Second-Brain, Typora-era) counted; Typora's model |
| `research/liminal.md` | The Tauri/days attempt: what it built, what it planned, what carries over |
| `research/typora.md` | Typora 1.14 studied from its source, CSS, release notes and hands-on use: why it won, how each part works, what pile takes (details in `research/typora/`) |
| `research/block-editor.md` | Building a Typora-model block editor in GPUI: what exists in Rust (velotype, writ, …), why so few, what GPUI gives, component plan and estimate (details in `research/block-editor/`) |
| `research/editor-core/` | Evidence for `PLAN-editor.md`, read in source: CodeMirror 6 state and view, Zed's editor, markdown parsers (measured), ropes, segmentation vs AppKit, macOS key bindings, AccessKit; benchmark and AppKit probe sources |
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
