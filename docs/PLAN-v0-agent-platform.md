# pile v0: the agent platform: compatible, extensible, sandboxed

Status: **Plan (2026-10-08), not started** (M4 in `PLAN-v0-core-flows.md` §10, after Ask). Child of
`PLAN-roadmap.md`. It answers three concerns:
1. Does an own agent loop lock people out of the tools, skills and MCP servers they already use?
2. Sandboxing from day 1.
3. Many threads at once, each with its own workspace, the way Delta does it.

> **To be revised after threads (roadmap rev 5, 2026-10-12).** Hosting an existing agent over ACP for anything that
> writes or runs commands is now the direction, and how any agent's writes reach your files is decided by the
> threads plan (`research/threads.md`), which may replace §6's per-thread workspaces. Skills, MCP and the sandbox
> below still stand.

Research:
- `research/agent-extensibility.md`: MCP / `rmcp`, config formats, Agent Skills, ACP.
- `research/sandboxing.md`: Seatbelt, proxies, VMs, bhatti.
- `research/delta-local.md`: Delta's workspaces, reverse-engineered on this Mac.

## The answer in one paragraph

Compatibility comes from three **standards**, not from whose loop it is:
- `SKILL.md` skills: ~35 clients, including Claude Code, Codex, Cursor and Gemini CLI.
- `mcpServers` tool config: one JSON shape shared by Claude Desktop, Claude Code, Cursor, VS Code and Copilot; Zed,
  Codex, Gemini, opencode and goose need small adapters.
- ACP, for bringing whole agents: ~40 agents in the official registry.

pile speaks all three. Its own loop stays because only an own loop can guarantee the three things pile promises:
zero-retention routing, "the agent can't change your files" in v0, and pile's workspace rules once agents can make
changes. External agents talk to their own providers and write files directly; even Claude's ACP adapter stopped
routing file access through the client (`agent-extensibility.md` §4.2).

Sandboxing is day 1. Every process pile starts runs inside a macOS Seatbelt profile generated for that process
alone; in v0 those processes are MCP servers. Delta has no sandbox at all (`delta-local.md` §5).

## 1. Shape

```mermaid
flowchart LR
  UI["Thread panel"] -- "ACP v1 session/update events" --> TB{{"ThreadBackend"}}
  TB --> PA["PileAgent (v0)<br/>own sans-IO loop"]
  TB -.-> AA["AcpAgent (later)<br/>Claude Code, Codex, Gemini, goose… over stdio"]
  PA --> SK["SkillRegistry<br/>SKILL.md, agentskills.io rules"]
  PA --> MH["McpHost (rmcp)"]
  MH --> SB["ProcessSandbox<br/>Seatbelt profile per process"]
  MH --> PX["Egress proxy<br/>per-process domain allowlist"]
  AA -.-> SB
  AA -.-> WS["Workspaces (step 1)<br/>APFS clone per thread"]
```

- The thread panel consumes **ACP v1's event vocabulary** (message chunks; tool calls with kind, status, locations
  and content; permission requests; stop reasons). That is also how Zed and Delta structure it: Delta's log says
  "Using the real agent with ACP routing".
- pile's own agent is one implementation of `ThreadBackend`. An external ACP agent is another, and adding it later
  is a transport, not a redesign.
- We use the `agent-client-protocol` crate's v1 **schema types only** (Apache-2.0, pinned exactly, wrapped in one
  module) and no transport in v0. The crate went 1.x → 3.x in four months, which is why it's wrapped.

```rust
pub trait ThreadBackend {
    fn new_session(&self, scope: ReadScope, mcp: &[McpServerSpec]) -> Task<Result<SessionId>>;
    fn prompt(&self, session: SessionId, prompt: Prompt) -> Receiver<acp::SessionUpdate>;
    fn respond(&self, session: SessionId, request: RequestId, reply: PermissionReply);
    fn cancel(&self, session: SessionId);
}
```

## 2. What people can bring

| Bring | v0 | How | Later |
|---|---|---|---|
| **Skills** (instructions + references) | Yes | agentskills.io client rules (§3) | Scripts run, once a sandboxed shell exists |
| **MCP servers** | Yes | `rmcp` client; stdio servers run sandboxed; HTTP servers called by pile itself; import from other apps on request (§4) | Resources, prompts, sampling |
| **Whole agents** (Claude Code, Codex, Gemini CLI, goose…) | No; the design keeps the slot | ACP host (§7) | After agent changes (roadmap step 1) |

## 3. Skills

- **Folders scanned**:
  - `~/Pile/agent/skills/` (pile's own).
  - `~/.agents/skills/` (the shared convention, read by Codex, opencode and others).
  - Optionally `~/.claude/skills/`, behind a toggle.
- **Project skills** inside a notes folder are ignored until you trust that folder. A folder you download shouldn't
  be able to instruct your agent.
- **Parsing is lenient, per the client guide.**
  - `name` and `description` are required.
  - A name that doesn't match its folder gets a warning but still loads.
  - Unknown frontmatter, including Claude-only fields, is ignored.
  - A name collision means pile's own skill wins, with a warning.
- **Progressive disclosure**:
  - Every request carries the catalog (name, description, location).
  - `read_skill(name)` loads the body and lists the skill's files.
  - References (markdown, JSON, scripts) are read with `read_file`.
- **Scripts are shown and read, never run**, in v0. A skill with `scripts/`, or `allowed-tools: Bash(...)`, shows a
  "needs shell" badge.
- Claude Code's `` !`cmd` `` body injection is never executed.

## 4. MCP in v0

**Config**:
- `~/Pile/agent/mcp.json` uses the common shape, so a snippet from any server's README pastes straight in:
  `{"mcpServers": {"name": {"command","args","env"} | {"url","headers"}}}`.
- **Import from…** reads Claude Desktop, Claude Code, Cursor, VS Code, Zed, Codex, Gemini CLI, opencode and goose
  configs, but only when you click it.
- Imported secrets go into the keychain, never into `mcp.json`.
- A `.mcp.json` found inside a notes folder is untrusted until approved per server.

**Transports**:
- **stdio**: a child process, always sandboxed (§5).
- **Streamable HTTP**: pile makes the requests itself, so there's no child process and the allowlist is enforced in
  pile. OAuth uses rmcp's state machine, pile's loopback listener (the same one as OpenRouter login) and the
  keychain.
- **Legacy SSE-only servers**: unsupported by rmcp 3.x, and pile says so.

**What the model sees**: tools named `mcp__<server>__<tool>`, only from servers you've enabled.

**Approval, v0's only permission prompt**:
- Tools that declare `readOnlyHint: true` run without asking.
- Every other call asks: *Allow once · Always for this tool · Deny*.
- The card shows the server and the exact arguments.
- The promise becomes precise: **pile's agent cannot change your files.** An MCP tool can act on its own service
  (create a Linear issue, say), but only after you say yes.

**Privacy, shown per call**: tool arguments go to *that server*. The model provider sees tool results as before.

**Off in v0**: sampling (a server asking pile's model to generate text), resources and prompts. Elicitation
(server asks you a question) renders as a form card. Roots are the thread's read scope.

## 5. Sandbox, day 1

| Tier | What runs there | Isolation |
|---|---|---|
| 0 | pile's own tools (read, list, search, read_skill), in-process | One `Policy` object checks every path: canonicalised, symlink escapes refused, deny list first |
| 1 | **Every process pile spawns**: MCP stdio servers in v0; skill scripts, a shell tool and ACP agents later | Seatbelt profile generated per process from the same `Policy` type |
| 2 (later, optional) | Untrusted or heavy workloads | A bhatti/krucible microVM: exec 1.2 ms warm, cold wake 77–142 ms, create 320–400 ms (`sandboxing.md` §3.3). Waits for krucible's egress policy |

**A Tier 1 profile for an MCP server**, with defaults you widen only with an explicit yes:

| Setting | Default |
|---|---|
| Read | System directories, the server's own install, its runtime (`/opt/homebrew`, `~/.nvm`… as detected). **Not your home folder** |
| Write | Its own state dir `~/Pile/.pile/mcp/<server>/` and a private temp dir |
| `HOME` | A per-server fake home |
| Always denied | `~/.ssh`, `~/.aws`, `~/.gnupg`, `~/Library/Keychains`, cookies, `.pile/` config. Rename-out-of-deny and `F_TRANSFEREXTENTS` tricks are blocked (Codex/Anthropic lessons) |
| Network | **None** unless the server declares domains you approve; then only pile's local proxy, which allows only those domains and refuses loopback and link-local addresses after resolving |
| Environment | Empty except `PATH`, `HOME`, `TMPDIR`, `LANG` and the variables the server declares; secrets come from the keychain at spawn |
| Apple Events, unix sockets | Denied |

**Mechanism**:
- `/usr/bin/sandbox-exec -p <profile> -D WRITABLE_ROOT_0=… -- <cmd>`: absolute path, canonicalised roots, values
  passed as parameters, never spliced into the profile text. This is the pattern Codex, Anthropic's
  sandbox-runtime and Gemini CLI all ship.
- About 300–500 lines of Rust, porting Codex's Apache-2.0 base policy with a NOTICE entry.
- It sits behind `trait ProcessSandbox` in case Apple ever removes the binary (deprecated in docs since ~2016, still
  present here and used by all three).

**Fail closed**: if the profile can't be applied, the server doesn't start. There's no "run unsandboxed" fallback
(Claude Code has one by default; pile won't).

**Denials are visible**:
- Each profile carries a tag. One `log stream` watcher maps denials back to the server.
- The thread shows "Blocked: github-mcp tried to read ~/Documents/x" with *Allow once · For this server · Never*.
- The model gets a clear "blocked by pile's sandbox" result instead of a confusing permission error. That fixes the
  old pile's misdiagnosis problem (`research/old-pile-and-openrouter.md` §1.6.4).

**Never sandboxed, never exposed**: model requests (OpenRouter, Ollama) are made by pile itself; API keys never
enter a child's environment.

## 6. Many threads at once, and workspaces

**v0**:
- Threads run concurrently: each is its own `Run` and stream, with up to 4 answering at once.
- The read-only agent needs no workspace; it reads `~/Pile` directly, with open buffers winning.
- MCP servers are shared across threads, one sandboxed process per server.

**How Delta does it** (`delta-local.md` §3–4, observed on this Mac):
- Each thread gets its own **separate git clone** at `<repo>/.delta/clones/<id>/` (git objects shared with your repo
  through `alternates`), with its working tree at `<repo>/.delta/worktrees/<id>/`.
- Remotes are `origin`, plus `local` pointing at your repo with `receive.denyCurrentBranch=updateInstead`. That's
  how "bring changes in" updates your checkout.
- A baseline of every branch is recorded, `.git/info/exclude` hides `.delta/`, and DeltaDB in SQLite holds the
  authoritative copy.
- Archiving deletes the working tree and keeps the clone. Limits are 4 sub-agents per thread, 8 total.
- There is no sandbox: commands run with your full privileges.

**pile's design for agent changes (roadmap step 1)**, written now so v0 doesn't paint it into a corner:
- Workspace per thread: `~/Pile/.pile/workspaces/<thread-id>/`.
  - It's an **APFS `clonefile`** copy of the files in scope: copy-on-write, near-instant, no extra disk until
    something changes. It's on the same volume as `~/Pile` by construction.
  - Delta writes real copies.
- At creation pile records a baseline: the hash of each file and its edit-log sequence number.
- The workspace is the **only writable root** in that thread's sandbox profile, so the sandbox and the workspace are
  one mechanism.
- **Bring-back**:
  - Diff workspace against baseline to get the agent's changes; diff the current file against baseline to get yours
    since.
  - Review hunk by hunk, merge three ways.
  - Accepted hunks are applied through the editor (one writer, undoable) and logged with `src: "agent"`.
- **Archive** drops the clone's files and keeps the baseline and the agent's diff, which is enough to restore.
- One-off files outside `~/Pile`: the workspace holds a clone of just that file, with a path map back.
- For git folders: clone with `--reference --dissociate`, or an APFS clone of the repo. Delta's bare alternates
  depend on your `.git/objects` and could break under `git gc --prune`.

## 7. Bringing whole agents (after step 1, designed now)

- **Registry**: the official ACP registry. Install `binary` entries first; `npx` entries only if Node is already
  installed. pile won't bundle Node for a notes app; Delta and Zed run `@agentclientprotocol/claude-agent-acp` via
  npx.
- **Per thread**:
  - one ACP session with `cwd` set to the thread's workspace;
  - pile's approved MCP servers forwarded in `session/new`;
  - the agent process inside a Tier 1 profile whose only write root is that workspace, with network limited to
    that vendor's hosts through the proxy;
  - permission requests on the same card UI.
- **Honest labelling**: the thread shows "Claude Code: goes to Anthropic under your account; not ZDR-routed by
  pile".
- **Known friction**: agents with their own sandbox (Codex, Claude Code) may fail when nested inside pile's. Run
  them in their no-sandbox mode inside pile's profile, and test that per agent.

## 8. Dependencies and footprint

| Added | Why | Notes |
|---|---|---|
| `rmcp` 3.x (`client`, `transport-child-process`, `transport-streamable-http-client-reqwest`, `auth`; no default features) | MCP | 8M downloads/month, official SDK, used by Codex and goose. Needs tokio: the same small runtime as the SSE client |
| `agent-client-protocol` 3.x, schema types only | ACP-shaped thread events | Pinned exactly; wrapped |
| `reflink-copy` | APFS clones (step 1) | Not in v0 |

Spike S4 measures the binary-size and startup cost of `rmcp` and runs the real sandbox smoke test on this Mac.

## 9. Acceptance (added to v0)

1. **Kernel tests on macOS CI** for a sandboxed stdio server:
   - can't read `~/.ssh`;
   - can't write outside its state dir;
   - `mv`-out-of-deny fails;
   - with no declared domains it can't connect anywhere;
   - with `api.github.com` declared it reaches only that.
2. If the profile can't be applied, the server doesn't start and pile says why. The rest of pile keeps working.
3. Importing from Claude Desktop's and Cursor's configs reproduces their servers; no secret lands in `mcp.json`.
4. A tool without `readOnlyHint` never runs without a yes; the card shows the server and arguments.
5. A skill folder copied unchanged from `~/.claude/skills` loads. A project-folder skill doesn't load until trusted.
6. Two threads answering at once: both stream, typing still meets the keystroke bar (core-flows §9, acceptance
   2), and cancelling one doesn't touch the other.
7. The privacy test still holds with MCP in the loop: model requests carry the ZDR block; no key appears in any
   child's environment.

## 10. Not in v0

ACP external agents; running skill scripts or any shell tool; agent workspaces and changes (step 1); MCP sampling,
resources and prompts; the krucible backend.

## Open questions

1. **Auto-run `readOnlyHint` tools?** The hint is self-declared by the server, so trusting it means trusting the
   server. Proposed: yes for servers you added yourself, no for imported ones until you've used them once.
2. **Runtimes for stdio servers**: rely on the `npx`/`uvx`/`node` you have installed (proposed), or have pile manage
   runtimes the way Zed does?
3. **`~/.claude/skills`** scanned by default, or only after opting in?
4. **ACP types**: use the crate's schema types (proposed) or mirror them in our own enum to avoid its churn?
