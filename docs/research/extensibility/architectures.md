# Extension architectures: what pile can learn from Raycast, Zed, VS Code, Neovim/Emacs, agent tools and macOS sandboxes

Research for pile's extensibility model (the L0–L5 hypothesis) and the "daily note as a view" question.
Researched 2026-10-12. Every claim has a URL or a `file:line` at a pinned commit; anything else is marked
**[INFERENCE]**. Star counts, download counts and registry sizes come from the GitHub, npm and registry APIs on that
date.

**Clones made for this report** (new directories; nothing existing in `~/ref` was touched):

| Dir | Repo @ commit | Licence |
|---|---|---|
| `~/ref/zed-ext` (sparse) | zed-industries/zed @ `93d745668805029476e6d7fbb19652116fed51de` | extension_api Apache-2.0; extension_host GPL-3.0-or-later |
| `~/ref/sandbox-runtime` | anthropics/sandbox-runtime @ `5507fb0e639c00f845554336ece62e27af5b1bb7` | Apache-2.0 |
| `~/ref/codex` (sparse) | openai/codex @ `a9b0815167c27ab13719dd12d13b63e02b70d221` | Apache-2.0 |

**Source pins and path prefixes used below.** Raycast `RC` = `raycast/extensions@82ebb718ad4724d505f15b17358ce64abc4c281c`;
VS Code `VSC` = `microsoft/vscode@c480e9e49e2a116c458518ecbdec56d50e4af3d2`; `Z` = https://github.com/zed-industries/zed/blob/93d745668805029476e6d7fbb19652116fed51de;
`N` = https://github.com/neovim/neovim/blob/89370c06d73b471187e1c43743ce01bb8bd7e8d4; `E` = https://github.com/emacs-mirror/emacs/blob/b2363e0b92784c4d365a3a1395ce132793dcd736;
§6 paths are relative to the srt and codex clone roots; `anthropics/claude-plugins-official@f359d43` read via the GitHub API.

## Summary in eight lines

1. **A markdown file with frontmatter is the manifest, everywhere.** SKILL.md is read by Claude Code, Codex, fx,
   Raycast and VS Code; Claude subagents and AGENTS.md (60k+ repos) follow the same pattern (L0/L1).
2. **Skill and user command are one artefact.** Claude Code merged commands into skills; Codex and fx use `$name`.
3. **Triggers exist everywhere, standardised nowhere.** Emacs `-hook`, Neovim autocmds, Claude/Codex `hooks.json`
   (now one shape), Raycast `interval`, Claude routines; Agent Skills has no trigger field.
4. **Incidents come through triggers, config and updates, not the API**: repo hooks ran before the trust dialog
   (CVE-2025-59536); sandboxed code wrote a hooks file (CVE-2026-25725); stolen/leaked publish tokens + auto-update
   (GlassWorm, Open VSX); tools changed after approval (postmark-mcp); plain markdown delivered malware (ClawHavoc,
   341 of 2,857 skills).
5. **No permission model was ever added after launch**: VS Code #52116 (open since 2018), Raycast #200 (closed
   unshipped); Zed has capabilities but defaults them to allow-all.
6. **Extensions that draw UI are either unsandboxed in-process code** (Claude mods, Neovim, Emacs, Raycast) **or
   sandboxed web in a host-owned frame** (VS Code webviews, MCP Apps). Zed's WASM still draws nothing.
7. **"View" has three precedents**: computed, never saved (org-agenda, VS Code virtual docs); materialised between
   markers, regenerated on command (Org dynamic blocks, Zed slash output); custom UI over real text (custom editors).
8. **macOS child sandboxing = `sandbox-exec` + deny-default SBPL + localhost proxy** (srt, Codex). Real escapes were
   host-side: following symlinks or loading config a sandboxed process wrote.

## 1. Raycast

**Scale.** `raycast/extensions` monorepo: 7,778 stars, 7,126 forks, MIT, created 2021-09-21, 1,587 open issues, 318 open PRs (GitHub API, 2026-10-12). `extensions/` holds **3,404** extension directories at RC commit (git tree API). `@raycast/api` npm: 260,484 downloads in the 30 days to 2026-10-10 (api.npmjs.org). Store requires `"license": "MIT"` ([store prep](https://developers.raycast.com/basics/prepare-an-extension-for-store)).

**Extension surfaces** ([manifest docs](https://developers.raycast.com/information/manifest)):
- *Commands*, `mode`: `view` (pushes a React view on Raycast's nav stack), `no-view` (fire-and-forget, e.g. open URL), `menu-bar` (returns a Menu Bar Extra).
- *Background*: `interval` on `no-view`/`menu-bar` commands, "launched in the background every X seconds/minutes/hours/days … minimum value is 1 minute".
- *Arguments* (`text`/`password`/`dropdown`, typed inline in root search) and *preferences* (`textfield`, `password`, `checkbox`, `dropdown`, `appPicker`, `file`, `directory`; extension- or command-level; `required: true` blocks launch until set).
- *AI tools*: `tools[]`, each mapping to `src/tools/<name>.ts`; a default-exported function taking one object; JSDoc comments become the schema/description the model sees ([AI concepts](https://developers.raycast.com/ai/learn-core-concepts-of-ai-extensions)). Tools "don't show up in the root search and the user can't directly interact with them" ([Tool ref](https://developers.raycast.com/api-reference/tool)).
- *`ai` block / `ai.yaml`*: `instructions` (system message added "whenever the extension is mentioned"), `evals`, `modelProvider`, **`skills`** (bundled [Agent Skills](https://agentskills.io/specification) in `skills/<name>/SKILL.md`; description read from SKILL.md frontmatter), and **`mcp`** (one MCP server, http/sse/stdio, OAuth; "MCP tools and declared tools share the extension's AI identity") ([manifest docs](https://developers.raycast.com/information/manifest)).
- Since 1.103 (2025-09-15), Windows extensions can call Rust compiled into a bundled Windows exe via `#[raycast]` macros ([changelog](https://developers.raycast.com/misc/changelog)).

**Declaration** — `package.json` superset of npm's. Real snippet, `extensions/github/package.json` (RC, lines 287–291, 609–614, 691–698, 1210):
```json
{ "name": "unread-notifications", "title": "Unread Notifications",
  "description": "Shows unread notifications in the macOS menu bar.",
  "mode": "menu-bar", "interval": "15m", ... }
"tools": [ { "name": "get-notifications", "title": "Get Notifications",
             "description": "Get the list of notifications of current user" }, ...],
"ai": { "skills": [ { "name": "github-pull-request-review", "title": "Review Pull Requests" } ],
        "instructions": "- Always format pull requests and issues as markdown links: ...",
        "evals": [ { "input": "@github what's in my inbox?", "mocks": {"get-notifications": []},
                     "expected": [ { "callsTool": "get-notifications" } ] } ] }
"@raycast/api": "^2.5.0"
```
The GitHub extension ships 16 tools incl. `merge-pull-request`, `close-issue`, `run-workflow` (same file, 609–690) — i.e. write-capable tools are normal.

**Tool confirmation contract** ([Tool ref](https://developers.raycast.com/api-reference/tool)): tool module may export `confirmation: Tool.Confirmation<Input>`, called *before* the tool with the same input; returns `{style?: Action.Style (Regular|Destructive), info?: {name,value}[], message?, image?}` or **`undefined` to skip** ("useful for tools that conditionally perform destructive actions"). Cancel → tool not run. Confirmation is therefore *author-declared*, not host-enforced: a tool with no `confirmation` export just runs. [INFERENCE from docs: no host-side classification of side effects.]

**Runtime/isolation** ([Security](https://developers.raycast.com/information/security)): Raycast spawns "a **single child Node.js process** where extensions get loaded and unloaded"; IPC over stdio "thin RPC protocol that only exposes a defined set of APIs". Each extension runs in "its own v8 isolate (worker thread)… limited heap memory". Node runtime is Raycast-managed, auto-downloaded, binary-verified. UI: React with a custom **reconciler** that turns the tree into native AppKit components — no webviews ("Sorry if that's disappointing to any webview fans") ([blog](https://www.raycast.com/blog/how-raycast-api-extensions-work)). Runtime is Node 22 + React 19 since 1.94.0 (2025-03-19) ([changelog](https://developers.raycast.com/misc/changelog)).
- **Can write files? Yes.** "Extensions are **not further sandboxed** as far as policies for file I/O, networking, or other features of the Node runtime are concerned". Only permission prompts are macOS TCC prompts granted to Raycast (parent), which then apply to *all* extensions ([Security](https://developers.raycast.com/information/security)). Secrets: `password` prefs + LocalStorage in an encrypted DB scoped per extension (same page). Keychain-access requests are rejected at review ([store prep](https://developers.raycast.com/basics/prepare-an-extension-for-store)).

**Distribution/review.** PR into the monorepo; "members from Raycast and the community collaboratively review"; CI validates manifest schema, assets, author, build/type errors; "More CI pipeline tooling for automated static security analysis is planned" ([Security](https://developers.raycast.com/information/security)). All Store extensions are open source; built artifact is uploaded to the Store and **auto-updated** on users' machines ("we think of this as a security feature"). Guidelines ban external analytics, opaque binaries, binaries downloaded from author-controlled servers ("we cannot guarantee that you won't replace the binary with malicious code after the review"), and custom navigation stacks ([store prep](https://developers.raycast.com/basics/prepare-an-extension-for-store)). Enterprise orgs get an extension **allow-list**; non-listed installed extensions "stop working" ([manual](https://manual.raycast.com/enterprise/extensions-allow-list)). Repo runs a stale-PR/issue closing workflow ([actions](https://github.com/raycast/extensions/actions/workflows/stale.yml)).

**API versioning.** `@raycast/api` 1.x ran 2021→2026 (1.25.0 2021-10-13 … 1.104.25 2026-08-18) with codemod migrations via `npx ray migrate` ([migration](https://developers.raycast.com/misc/migration)). **2.0.0 (2026-08-25)** "brings the extension API to the new Raycast desktop app on macOS and Windows"; changes are mostly additive (`environment.entryPointType` "command"|"tool"; `commandName` kept as deprecated alias; macOS common shortcuts rebound) ([changelog](https://developers.raycast.com/misc/changelog)). 2.x then shipped 29 releases in 7 weeks (npm `time`). Store guideline: "Ensure you are using the latest Raycast API version" ([store prep](https://developers.raycast.com/basics/prepare-an-extension-for-store)). Manifest `platforms` (default `["macOS"]`) added for the Windows port; only Windows-tested extensions are released there ([changelog 1.103.0](https://developers.raycast.com/misc/changelog)).

**What went wrong.**
- **No sandbox, years of asks.** Issue [#200 "Extension sandboxing and permissions system"](https://github.com/raycast/extensions/issues/200) (2021-10-23, 84 reactions, 22 comments; closed 2023-01-05 with "we want to address… foreseeable future"). 2024-02-16 maintainer: experimenting with Node permissions, but "it's not possible to specify a set of domains… nor… restrict the file system" granularly; users called it "a dealbreaker". Security doc still says "not further sandboxed" in 2026.
- **Windows port friction**: platform-gated extensions, behavioural gaps e.g. [#31348](https://github.com/raycast/extensions/issues/31348) (Clipboard HTML dropped on Windows, @raycast/api 2.4.1); Windows changelog lists fixes like "extension updates failing on Windows for extensions that include AI skills" ([changelog](https://www.raycast.com/changelog/windows)).
- No public malicious-extension incident found in searches [INFERENCE: review + open source + MIT-only has held so far; absence of evidence].

**pile-relevant takeaways**
- Raycast already converged on pile's L1 stack: SKILL.md skills + one MCP server + typed tools + plain-text `instructions` + evals, all declared next to the manifest — copy the *shape* (`skills/<name>/SKILL.md`, `ai.yaml`), it's becoming cross-tool.
- `interval` (min 1m) on headless commands is a cheap, declarative L2 trigger; pile triggers can be just as small.
- Native UI from a declarative tree (React→AppKit, no webview) keeps look-and-feel; pile's L4 "skill fills a fenced block with text" is an even narrower version — good.
- Author-exported `confirmation` that may return `undefined` is not a safety boundary; pile should make the *host* decide confirmation from declared effects (e.g. "writes files outside block").
- "Reviewed + open source + auto-update" is Raycast's whole security story; it doesn't scale to unreviewed sideloads, and a single shared Node process with full FS access is exactly what pile's "sandboxed, text-only output" rule avoids.

## 2. Zed (WASM components via WIT, no UI)

**Numbers.** zed: 91.6k★ (GitHub API, 2026-10-12). Registry repo `zed-industries/extensions`: 1,924★, 2,667 forks, **1,574 entries** in `extensions.toml` at `c63c15c` (2026-10-09), **363 open PRs** (GitHub search API, 2026-10-12). Licences: `zed_extension_api` crate is Apache-2.0 (`Z/crates/extension_api/Cargo.toml:11`); `extension_host` is GPL-3.0-or-later (`Z/crates/extension_host/Cargo.toml:6`); since 2025-10-01 every published extension must carry one of 9 permissive/GPL licences or CI fails (`Z/docs/src/extensions/publishing/license-requirements.md:8-22`).

**Surfaces** (manifest keys, `Z/crates/extension/src/extension_manifest.rs:86-125`): `themes`, `icon_themes`, `languages` (tree-sitter `grammars` + `.scm` queries), `language_servers`, `context_servers` (MCP), `slash_commands`, `snippets`, `debug_adapters`, `debug_locators`, `language_model_providers`, plus `capabilities`. Declarative parts (themes = JSON, languages = TOML + Scheme queries) need no code; anything procedural is Rust→wasm (`Z/docs/src/extensions/developing-extensions.md:79-92`).

**Declaration** — `extension.toml` (`Z/docs/src/extensions/developing-extensions.md:46-54`):
```toml
id = "my-extension"
name = "My extension"
version = "0.0.1"
schema_version = 1
authors = ["Your Name <you@example.com>"]
repository = "https://github.com/your-name/my-zed-extension"
```
MCP is one table header plus a Rust `context_server_command` impl: `[context_servers.my-context-server]` (`Z/docs/src/extensions/mcp-extensions.md:17-19`).

**WIT surface (latest `since_v0.8.0/extension.wit`).** Guest *imports*: `context-server, dap, github, http-client, platform, process, nodejs` (`:4-10`); `get-settings` (`:51`), `download-file` (`:57`), `make-file-executable` (`:62`), `set-language-server-installation-status` (`:65`); `worktree` resource with `read-text-file`, `which`, `shell-env` (`:70-78`); a **write-only `key-value-store.insert`** passed only to `index-docs` (`:87-91`, `:170`). `http-client.fetch`/`fetch-stream` (`http-client.wit:55,66`), `process.run-command` (`process.wit:28`), `nodejs.npm-install-package` (`nodejs.wit:12`). Guest *exports* are all host-pulled callbacks returning data: `language-server-command` (`:94`), LSP init/workspace config + JSON schemas (`:99-118`), `labels-for-completions/symbols` (`:146-147`), `run-slash-command` (`:154`), `context-server-command/configuration` (`:157-160`), `index-docs` (`:170`), five DAP hooks (`:173-178`). No buffer/editor/UI handle exists anywhere in the WIT [INFERENCE from full import list].

**Slash commands were materialised text.** `slash-command-output { text: string, sections: list<slash-command-output-section{range,label}> }` (`Z/crates/extension_api/wit/since_v0.8.0/slash-command.wit:17-25`); old docs: "contains the textual output of the command in the `text` field… sections… rendered as creases in the Assistant's context editor" (https://github.com/zed-industries/zed/blob/v0.170.4/docs/src/extensions/slash-commands.md#L38). I.e. output was inserted into the text-thread buffer as plain text with folded ranges.

**API versioning.** One frozen WIT directory per API version: `since_v0.0.1, 0.0.4, 0.0.6, 0.1.0, 0.2.0, 0.3.0, 0.4.0, 0.5.0, 0.6.0, 0.8.0` (`Z/crates/extension_api/wit/`). Host keeps a bindgen module + `Extension` enum variant per version and dispatches on the extension's declared API version (`Z/crates/extension_host/src/wasm_host/wit.rs:1-10,95-104,118-170`). New versions are staged: Stable/Preview accept only `0.0.1..=0.7.0`, Dev/Nightly up to 0.8.0 (`wit.rs:60-70`; `since_v0_6_0.rs:12` MAX=0.7.0). Old WIT stays forever, so the host shims 10 ABIs [INFERENCE].

**Runtime/isolation.** Wasmtime component model; `epoch_interruption(true)` with a 1-tick deadline that yields back to the executor (`Z/crates/extension_host/src/wasm_host.rs:572,686-687`) — cooperative time-slicing, not a kill. WASI ctx: inherit stdio, **one preopened dir = the extension's own work dir, `FsPerms::ReadWrite`** (`wasm_host.rs:742-763,749`). Motivation: "We wanted to make it impossible for an extension to crash Zed… we had seen crashes due to bugs in third-party external scanners" (https://zed.dev/blog/language-extensions-part-1, 2024-04-18).

**Capabilities.** Three kinds: `process:exec`, `download_file`, `npm:install` (`Z/crates/extension/src/capabilities.rs:15-19`). `grant_exec` requires the command to be both declared in the manifest **and** allowed by the user's `granted_extension_capabilities` (`Z/crates/extension_host/src/capability_granter.rs:23-47`); download/npm check only the user setting (`:49-75`). Setting parsed at `Z/crates/extension_host/src/extension_settings.rs:45-62`; enforced in `run_command` (`since_v0_8_0.rs:901-907`), `npm_install_package` (`:792-798`), `download_file` (`:1076-1084`). **Default grants everything**: `{process:exec "*" ["**"]}, {download_file "*" ["**"]}, {npm:install "*"}` (https://github.com/zed-industries/zed/blob/93d745668805029476e6d7fbb19652116fed51de/assets/settings/default.json#L2350-L2354). Docs warn removing them "will likely make many extensions non-functional" (`Z/docs/src/extensions/capabilities.md:39`). `fetch`/`fetch_stream` call `http_client.send` with **no capability check** (`since_v0_8_0.rs:634-665`). Spawned processes (LSPs, MCP servers, DAPs) run natively, unsandboxed [INFERENCE: nothing in `run_command` path confines the child].

**Distribution/review.** Extension = git repo added as a submodule + entry in `zed-industries/extensions`; CI compiles with `extension_cli`, uploads `archive.tar.gz` + `manifest.json` to S3; zed.dev polls S3 "every few minutes" (https://zed.dev/blog/zed-decoded-extensions, 2024-10-21). Human PR review with rules: no duplicates, "Do not misuse the extension API to work around its current limitations", "Do not read or modify anything outside the environment Zed designates" (`Z/docs/src/extensions/publishing/prerequisites.md`). Review lag admitted: "first feedback within a few weeks… up to one or two months… large backlog"; stale after 3 weeks of author silence (`Z/docs/src/extensions/publishing/faq.md:10-28`).

**Why no UI.** Long-standing request "Webview via Extensions" #21208 (opened 2024-11-26, 28 comments, label `never stale`); staff: "significant work as for how to expose this the API in a platform agnostic way… I want to manage expectations… likely still a ways off" (https://github.com/zed-industries/zed/issues/21208). Community "RFC: Visual Extension API – sidebar panels, status bar items, custom views" (https://github.com/zed-industries/zed/discussions/53403). Still no panel/view API in WIT v0.8.0 (above).

**What went wrong.**
- **AI surfaces churned twice.** Extension slash commands removed with text threads (PR #52757, merged 2026-03-31, −17,682 lines: https://github.com/zed-industries/zed/pull/52757); docs now "Extension-provided slash commands have been removed… use MCP Servers instead" (`Z/docs/src/extensions/slash-commands.md:9-11`). Agent-server (ACP) extensions deprecated as of v1.5.0 for the ACP Registry (`Z/docs/src/extensions/agent-servers.md`); reason: agents "needed to be exposed as extensions for each client… without waiting for Zed's extension review" (https://zed.dev/blog/acp-registry, 2026-01-28). The `run-slash-command` export still lives in every WIT ≥0.1.0 — dead ABI [INFERENCE].
- **Central pipeline = single point of failure**: "Installing extension is now broken", severity S0, all users, 2026-04-20, resolved same day (https://github.com/zed-industries/zed/issues/54280).
- **Permission theatre risk**: allow-all defaults + ungated HTTP + native child processes mean the sandbox protects Zed's *process* from crashes far more than the *user* from extensions [INFERENCE from cites above].

**pile-relevant takeaways**
- Copy the *pull* shape: extensions export pure functions the host calls (`command`, `config`, `labels`) and return data; the host owns side effects. Matches "extensions only produce text".
- Slash-command output `{text, sections}` is exactly pile's L4 fenced-block fill: text materialised into the doc, ranges labelled — but Zed deleted it when its chat UI changed; tie pile's block format to the *file*, not a UI surface.
- Frozen per-version WIT dirs + host dispatch is a workable L5 compatibility story, but costs N shims forever; stage new versions behind nightly as Zed does.
- Capabilities must default-deny and cover network too; Zed's allow-all default and unchecked `fetch` are the anti-pattern.
- Don't own a per-agent extension type: Zed reversed to a cross-editor registry (ACP Registry). pile should consume MCP/ACP registries, not wrap them.
- Central human review doesn't scale (363 open PRs, months of lag); plan for unreviewed local installs from day one.

## 3. VS Code

**Scale.** `microsoft/vscode` 193,594 stars, MIT. Marketplace gallery API reports TotalCount **152,220** items targeting `Microsoft.VisualStudio.Code` (POST `marketplace.visualstudio.com/_apis/public/gallery/extensionquery`, 2026-10-12) [INFERENCE: may include hidden/unlisted]. Open VSX search `totalSize` **19,386** (`open-vsx.org/api/-/search`); `eclipse/openvsx` 2,057 stars, EPL-2.0.

**Extension hosts** ([Extension Host](https://code.visualstudio.com/api/advanced-topics/extension-host)): **local** (Node, same machine as UI), **web** (Browser WebWorker, needs `browser` entry), **remote** (Node in container/SSH/WSL/Codespace). `extensionKind: ["ui"|"workspace"]` picks location. The host "prevents extensions from: impacting startup performance, slowing down UI operations, modifying the UI" — extensions never touch the DOM; UI is via contribution points + webviews.

**Activation & contributions.** Lazy loading via `activationEvents` (`onLanguage:`, `onCommand:`, `onCustomEditor:`, `onFileSystem:scheme`, `onUri`, `onStartupFinished`, `*`); since 1.74 contributed commands/views/languages/custom editors activate implicitly ([activation events](https://code.visualstudio.com/api/references/activation-events)). 38 `contributes.*` points documented ([contribution points](https://code.visualstudio.com/api/references/contribution-points)). Real manifest, `extensions/markdown-language-features/package.json` (VSC, lines 10–47):
```json
"enabledApiProposals": ["agentEditorComments", "customEditorDiffs", "documentDiff", ...],
"engines": { "vscode": "^1.70.0" },
"main": "./out/extension", "browser": "./dist/browser/extension",
"activationEvents": ["onLanguage:markdown", "onLanguage:prompt", "onLanguage:instructions",
                     "onLanguage:chatagent", "onLanguage:skill", "onWebviewPanel:markdown.preview"],
"capabilities": { "virtualWorkspaces": true,
  "untrustedWorkspaces": { "supported": "limited", "description": "%workspaceTrust%",
                           "restrictedConfigurations": ["markdown.styles"] } }
```
(Note `onLanguage:skill` / `instructions` / `prompt`: VS Code now treats agent-instruction markdown as languages.)

**API stability.** `engines.vscode` gates install to clients with the needed API ([publishing](https://code.visualstudio.com/api/working-with-extensions/publishing-extension)). Stable API: "we give our best effort to avoid breaking API changes"; unstable APIs live as **proposals** — "subject to change, only available in Insiders… should not be used in published extensions", opted into via `enabledApiProposals` ([proposed API](https://code.visualstudio.com/api/advanced-topics/using-proposed-api)). Built-ins (above) use proposals freely — a first-party/third-party asymmetry.

**View-like documents** (relevant to pile L4):
- **`TextDocumentContentProvider`** — claim a URI scheme, return text from `provideTextDocumentContent(uri)`; documents are **read-only**, computed, "first class citizens… they cannot hide" (appear in open/close events) ([virtual documents](https://code.visualstudio.com/api/extension-guides/virtual-documents)).
- **`CustomTextEditorProvider`** — custom UI (webview) over a real file whose model is VS Code's standard `TextDocument`; VS Code owns save/undo/backup; one document model, many views. **`CustomEditorProvider`** brings its own model (binary), extension implements save/backup/undo ([custom editors](https://code.visualstudio.com/api/extension-guides/custom-editors)).
- **`NotebookSerializer`** — `deserializeNotebook(bytes)→NotebookData` cells and back; outputs persist only if the serializer writes them to the file. Output renderers "always rendered in a single `iframe`, separate from the rest of VS Code's UI" ([notebook](https://code.visualstudio.com/api/extension-guides/notebook)).
- **Webview isolation** — "an `iframe` within VS Code that your extension controls", message-passing only; scripts off by default (`enableScripts`), local files only via `asWebviewUri` within `localResourceRoots` (`[]` disallows all), and docs say this "does not offer complete security protection on its own" → add a CSP ([webview](https://code.visualstudio.com/api/extension-guides/webview)).

**Isolation/permissions.** Process isolation only, no capability model: "The extension host has the same permissions as VS Code itself… an extension can read and write files on your machine, make network requests, run external processes, and modify workspace settings" ([runtime security](https://code.visualstudio.com/docs/configure/extensions/extension-runtime-security)). Issue [#52116 "Extension Permissions, Security Sandboxing & Update Management Proposal"](https://github.com/microsoft/vscode/issues/52116) open since 2018-06-17 (399 reactions, 86 comments). Instead: **publisher trust dialog** on first install from a third-party publisher (since 1.97) ([runtime security](https://code.visualstudio.com/docs/configure/extensions/extension-runtime-security)), and **Workspace Trust** — protects the user from the *workspace*, not from extensions: Restricted Mode disables extensions lacking `capabilities.untrustedWorkspaces`, blocks tasks/debug, and `restrictedConfigurations` withholds workspace-set values; `workspace.isTrusted`/`onDidGrantWorkspaceTrust` API ([Workspace Trust guide](https://code.visualstudio.com/api/extension-guides/workspace-trust)).

**Marketplace review.** No human review. Multi-AV malware scan per publish, dynamic "clean room VM" detection, usage anomaly monitoring, name-squat protection for big publishers, block list with **auto-uninstall**, package signing, secret scanning; **verified publisher** = proven domain ownership + 6 months good standing ([runtime security](https://code.visualstudio.com/docs/configure/extensions/extension-runtime-security)). Forks can't use the MS Marketplace by its terms, so they use **Open VSX**: "one GitHub OAuth login, and you're a publisher… no review queue" ([Bloom](https://bloom.security/blog/extension-possession-one-click-to-take-over-every-extension-on-open-vsx)). **Cursor** proxies Open VSX via `marketplace.cursorapi.com` with automated malware analysis, ships Anysphere rebuilds of MS-only extensions, and warns "the same `publisher.extension` name can point to different publishers or code on Open VSX than on the Microsoft Marketplace" ([Cursor docs](https://cursor.com/help/customization/extensions.md)).

**What went wrong (cited incidents).**
- **2023-01 Aqua Nautilus**: typosquat `espenp.pretier-vscode` of Prettier; blue check "merely means that whoever the publisher is has proven the ownership of a domain" ([Aqua](https://www.aquasec.com/blog/can-you-trust-your-vscode-extensions/)).
- **2024-06 "Darcula" / ExtensionTotal** (Assaraf, Kruk, Dardikman): typosquat of Dracula Official with a bought domain to get verified; "infected" 100+ orgs; scan found **1,283 extensions with known malicious code (229M installs)**, 8,161 calling hardcoded IPs, 1,452 running unknown executables ([BleepingComputer](https://www.bleepingcomputer.com/news/security/malicious-vscode-extensions-with-millions-of-installs-discovered/)).
- **2025-02/03 Material Theme false positive**: two themes (9M+ installs) pulled and publisher banned over obfuscated sanity.io code; reinstated; Hanselman: "we moved fast and we messed up" ([BleepingComputer](https://www.bleepingcomputer.com/news/microsoft/microsoft-apologizes-for-removing-vscode-extensions-used-by-millions/), [vsmarketplace#1173](https://github.com/microsoft/vsmarketplace/issues/1173#issuecomment-2716936212)).
- **2025-06 Open VSX CVE-2025-6705**: publish-extensions build scripts ran untrusted code with a super-token → could take over every extension used by Cursor/Windsurf/VSCodium ([NVD](https://nvd.nist.gov/vuln/detail/CVE-2025-6705), [Koi](https://blog.koi.security/marketplace-takeover-how-we-couldve-taken-over-every-developer-using-a-vscode-fork-f0f8cf104d44)).
- **2025-09 WhiteCobra**: 24 crypto-stealing extensions across VS Code Marketplace/Open VSX targeting VS Code, Cursor, Windsurf ([BleepingComputer](https://www.bleepingcomputer.com/news/security/whitecobra-floods-vscode-market-with-crypto-stealing-extensions)).
- **2025-10 Wiz token leaks**: 550+ validated secrets in 500+ extensions, incl. Marketplace/Open VSX PATs enabling malicious updates to a 150,000 install base ([Wiz](https://www.wiz.io/blog/supply-chain-risk-in-vscode-extension-marketplaces)); Eclipse revoked leaked Open VSX tokens ([THN](https://thehackernews.com/2025/10/eclipse-foundation-revokes-leaked-open.html)).
- **2025-10→2026 GlassWorm** (Koi): first self-propagating extension worm, payload hidden in invisible Unicode, blockchain C2 ([Koi](https://www.koi.ai/blog/glassworm-first-self-propagating-worm-using-invisible-code-hits-openvsx-marketplace)); ~35,800 installs by 2025-10-19 ([Daily Security Review](https://dailysecurityreview.com/cyber-security/application-security/supply-chain-attack-glassworm-malware-infects-vs-code-extensions)); Open VSX declared it contained and "downplays" ([SecurityWeek](https://www.securityweek.com/open-vsx-downplays-impact-from-glassworm-campaign)); returned within weeks ([Koi wave 2](https://www.koi.ai/blog/glassworm-returns-new-wave-openvsx-malware-expose-attacker-infrastructure)), via leaked-token compromise of 4 established extensions 2026-01-30 ([Socket](https://socket.dev/blog/glassworm-loader-hits-open-vsx-via-suspected-developer-account-compromise)), wave 5 into MCP servers 2026-03 ([Koi](https://www.koi.ai/blog/glassworm-hits-mcp-5th-wave-with-new-delivery-techniques)).
- **2026-08 CVE-2026-13323**: stored XSS on open-vsx.org minted a non-expiring publish token on one click; top-10 Open VSX extensions = 320M downloads, "auto-update does the rest" ([Bloom](https://bloom.security/blog/extension-possession-one-click-to-take-over-every-extension-on-open-vsx)). Cursor user report of a malicious VSX extension installed via VS Code auto-transfer ([forum](https://forum.cursor.com/t/flawed-extension-scanning-malicious-extension-from-vsx-got-installed-from-vscode-extension-auto-transfer/166473)).

**pile-relevant takeaways**
- Process isolation ≠ permission isolation: VS Code's host protects the UI's *responsiveness*, not the user's files; 8 years of #52116 show retrofitting permissions is near-impossible — pile must start with capabilities.
- The repeated failure mode is **auto-update + publisher token**, not install-time review (Wiz, GlassWorm, CVE-2025-6705, CVE-2026-13323). If pile ever distributes extensions: pin by content hash, no silent code updates, cooldowns.
- `TextDocumentContentProvider` (read-only computed doc on a URI scheme) and `CustomTextEditorProvider` (UI over real text, host owns undo/save) are the two right primitives for pile's L4 blocks/views — the file stays the source of truth.
- Declarative contributions + lazy activation events let the host render menus/commands without running code; pile's L2/L3 declarations should be readable without executing anything.
- Workspace Trust is the right idea for pile's synced/shared folders: a pile folder from elsewhere shouldn't auto-run its triggers until trusted.
- Agent-format convergence: VS Code built-ins register `skill`/`instructions`/`prompt` languages — SKILL.md-as-declaration is mainstream.

## 4. Neovim and Emacs: in-process scripting

### 4.1 Neovim (in-process Lua, `vim.api`)

**Numbers.** neovim ~102k★ (https://github.com/neovim/neovim/milestone/48 header); lazy.nvim 21,646★; nvim-treesitter 14,456★ (GitHub API 2026-10-12). Neovim is Apache-2.0/Vim licence [INFERENCE: not re-fetched].

**Surfaces.** Anything: Lua runs in the editor process with `vim.api.*` (buffers, windows, floating windows, extmarks, highlights), autocommands, user commands, keymaps, `ui-events` for external UIs (`N/runtime/doc/api.txt:237-245`). Plugins *can* draw UI (floating windows/virtual text) and *can* write any file.

**Events = autocommands.** `nvim_create_autocmd()` (`N/runtime/doc/autocmd.txt:42`); file lifecycle `BufNewFile` (`:306`), `BufWritePost` (`:397`); `BufWriteCmd`/`FileReadCmd` (`:385,801`) let a plugin *replace* reading/writing — how virtual buffers like `fugitive://` exist [INFERENCE on fugitive]; `User` (`:1456`) for plugin-defined events.

**Declaration.** None mandatory: a plugin is a dir on `runtimepath` with `plugin/*.lua`, `lua/<mod>/`. Managers add specs + lockfiles: lazy.nvim (`lazy-lock.json`, lazy-load on "events, commands, filetypes, and key mappings", luarocks rockspec install — https://github.com/folke/lazy.nvim/blob/306a05526ada86a7b30af95c5cc81ffba93fef97/README.md); Neovim now ships `vim.pack` with a JSON `vim.pack-lockfile` and `vim.pack.add()` in `init.lua` (`N/runtime/doc/pack.txt:208-240`).

**API stability.** `:h api-contract`: functions "will NOT CHANGE after release" except additive (`opts` params, extra map fields, void→non-void); "Deprecated functions will not be removed until Nvim 2.0"; "Private" = undocumented or `nvim__x` — "versionless evolution, in the words of Rich Hickey" (`N/runtime/doc/api.txt:246-275`). But `vim.*` Lua stdlib is outside `nvim_*`: `:h deprecated` lists per-release churn, e.g. 0.13 deprecates `nvim_win_set_height/width`, renames autocmd key `"buffer"`→`"buf"`, renames `vim.F.if_nil()`→`vim.nonnil()` (`N/runtime/doc/deprecated.txt:16-40`); sections exist for 0.10–0.13 (`:62,108,164`).

**Isolation/security.** None for plugins [INFERENCE: no sandbox mechanism documented; plugins are ordinary Lua in-process]. Trust only for *project config*: `'exrc'` loads `.nvim.lua` only "if the files are in the |trust| list" (`N/runtime/doc/options.txt:2672-2679`), `:trust` keyed on content hash (`N/runtime/doc/editing.txt:1761`), `vim.secure.read()` (`N/runtime/doc/lua.txt:5149`). Modeline RCE: CVE-2019-12735 — ":source! command in a modeline" in Vim <8.1.1365 and Neovim <0.3.6 (https://nvd.nist.gov/vuln/detail/CVE-2019-12735).

**What went wrong.**
- nvim-treesitter `main` is "a full, incompatible, rewrite… specify the `master` branch (which is locked…)" (https://github.com/nvim-treesitter/nvim-treesitter/blob/main/README.md). Users hit `module 'nvim-treesitter.configs' not found`; maintainer: "you did not — against yearlong advice — specify the branch name" (https://github.com/nvim-treesitter/nvim-treesitter/issues/8347, 2025-12/2026-01; also discussion #8357).
- Bus factor: a fork formed because upstream "went dormant and its repository was archived after years in which nearly all maintenance had serialized on a very small team"; fork now deprecated after upstream returned (https://github.com/neovim-treesitter/nvim-treesitter, created 2026-04-06).
- Manager churn: lazy.nvim majors v10 (2023-07-06) and v11 (2024-06-24, adds rockspec/packspec packages) with ≥7 "BREAKING CHANGES" sections (https://github.com/folke/lazy.nvim/blob/306a05526ada86a7b30af95c5cc81ffba93fef97/CHANGELOG.md#L455-L466); now competing with built-in `vim.pack`.

**pile-relevant takeaways**
- The api-contract wording (additive-only, opts bags, private = undocumented) is a ready-made policy text for pile's L5 host API.
- Autocmd vocabulary (`BufNewFile`, `BufWritePost`, `User`) maps 1:1 onto pile L2 triggers; keep pile's set small and add `User`-style custom events.
- Content-hash trust (`:trust`) is the right primitive for repo-local declarations (e.g. a vault's `.pile/triggers`): re-prompt when the file changes.
- Breakage comes from *libraries* and managers, not the core API: pile should ship the manager + lockfile itself (Neovim had to, eventually).
- In-process scripting gives maximal power and zero safety; pile's "only produce text through the editor" rule is the inverse trade.

### 4.2 Emacs + Org (in-process elisp, hooks, advice)

**Numbers.** MELPA: **6,334** packages, MELPA Stable 3,490 (https://melpa.org/archive.json, https://stable.melpa.org/archive.json, 2026-10-12); 440.1M cumulative downloads, top: dash 6.53M, s 5.64M, magit 5.33M (https://melpa.org/download_counts.json). Emacs GPL-3.0.

**Declaration.** MELPA recipe (s-expr), e.g. `(magit :fetcher github :repo "magit/magit" :files ("lisp/magit*.el" …))` (https://github.com/melpa/melpa/blob/62b1143e6d9019a689b293bb8080838c69f6cf7a/recipes/magit). Packages are "built automatically on our server from the upstream source code… updated at intervals throughout the day"; MELPA (not Stable) builds "directly from the latest package source code" and "Most users should prefer MELPA" (melpa README L5-10,59-64). Maintainers review *new recipes* (CONTRIBUTING.org L9); subsequent upstream commits ship without review [INFERENCE from auto-build].

**Hooks.** "Most of the hooks in Emacs are *normal hooks*… lists of functions to be called with no arguments… name ends in ‘-hook’"; abnormal hooks take args/use return values, "end in ‘-functions’"; `-function` singular = one function (https://www.gnu.org/software/emacs/manual/html_node/elisp/Hooks.html). `(add-hook hook function &optional depth local)`; `local` adds to the buffer-local list with a `t` flag meaning "run the hook functions in the default value as well" (`E/doc/lispref/modes.texi:170,213-217`). Examples used by triggers-style setups: `before-save-hook`, `after-save-hook`, `find-file-hook` [INFERENCE: standard names, Standard-Hooks node not re-fetched — gnu.org timed out]. **Advice**: `add-function`/`advice-add` wrap any function or function-valued variable — "cleaner than redefining" (`E/doc/lispref/functions.texi:1912-1935,2011,2210`) — i.e. any package can rewrite any other's behaviour.

**Org capture.** Templates are data: `(setq org-capture-templates '(("t" "Todo" entry (file+headline "~/org/gtd.org" "Tasks") "* TODO %?\n  %i\n  %a") …))`; `%a` = link to where capture was invoked (https://orgmode.org/manual/Capture-templates.html). `%(EXP)` "Evaluate Elisp expression… replace it with the result" (https://orgmode.org/manual/Template-expansion.html) — templates are code.

**Org agenda = virtual view.** Six view types (agenda, TODO list, match, search, stuck, custom); "extracted information is displayed in a special agenda buffer. This buffer is read-only, but provides commands to visit the corresponding locations in the original Org files, and even to edit these files remotely" (https://orgmode.org/manual/Agenda-Views.html). Computed, never saved.

**Org dynamic blocks = materialised view.** `#+BEGIN: myblock :parameter1 value1 … #+END:`; `C-c C-x C-u` (`org-dblock-update`) updates at point, `C-u` prefix all in file; "Org removes content between the ‘BEGIN’ and ‘END’ markers… reads the parameters… as a plist… previous content… appended to the plist under :content"; writer named `org-dblock-write:myblock`, which just `insert`s text; built-in `clocktable`; "use the function `org-update-all-dblocks` in hook, such as `before-save-hook`" (https://orgmode.org/manual/Dynamic-Blocks.html).

**Security.** File-locals: "File-local variables can be dangerous… `eval`… `load-path` could execute Lisp code"; unknown-safe values prompt, `!` records as safe; `enable-local-variables` = `t` (ask) / `nil` / `:safe` / `:all`; `safe-local-variable-directories` skips prompts even for risky vars (`E/doc/emacs/custom.texi:1347-1420`). Emacs 30: new `trusted-content` option, Flymake elisp backend "disables itself with an 'untrusted content' warning"; "a major or minor mode must never set this option to ':all'"; fixes CVE-2024-53920 (`E/etc/NEWS.30:194-206,1651-1655`) — completion/byte-compile on untrusted elisp → arbitrary code via macro expansion (https://nvd.nist.gov/vuln/detail/CVE-2024-53920). Org itself: CVE-2024-30202 "arbitrary Lisp code is evaluated as part of turning on Org mode" (<29.3/Org 9.6.23, https://nvd.nist.gov/vuln/detail/CVE-2024-30202); CVE-2024-39331 `%(...)` link abbrev runs `shell-command-to-string` (<29.4/Org 9.7.5, https://nvd.nist.gov/vuln/detail/CVE-2024-39331); man.el shell injection CVE-2025-1244 (`E/etc/NEWS.30:191`).

**pile-relevant takeaways**
- Dynamic blocks are the closest precedent for pile L4: named marker block + params line → host clears body → named writer inserts text → saved in the file, regenerable. Adopt the shape (name, params, `:content` = previous body) with a skill as the writer instead of elisp.
- Agenda proves "virtual view" (computed, read-only, jumps back to source, edits remotely) and "materialised block" are both needed; pile can offer both from one query.
- Normal (`-hook`, no args) vs abnormal (`-functions`, args/return) is a clean trigger taxonomy; pile triggers should be "normal" (event in, text out) by default.
- Every Org CVE above is *data becoming code* (`%(...)`, file-locals, macro expansion on open). pile must never evaluate anything from note content or frontmatter without an explicit, content-hashed trust step.
- Advice-anything is why Emacs configs are fragile; pile should not let extensions wrap other extensions.

## 5. Agent-era extension: Claude Code, Codex, Agent Skills, AGENTS.md, MCP, fx

All docs read 2026-10-12. Claude Code docs moved from docs.claude.com to code.claude.com (the old URL 301s to
`https://code.claude.com/docs/en/hooks`).

### 5.1 Claude Code: six extension surfaces, layered by "where does the code run"

Anthropic's own comparison table is the cleanest statement of the layering anyone has published
(https://code.claude.com/docs/en/plugins/mods/overview, §"Compare mods, settings hooks, skills, and MCP servers"):

| | Mod | Settings hook | Skill | MCP server |
|---|---|---|---|---|
| What it is | JS/TS functions Claude Code calls **in its own process** | shell command / HTTP / prompt run on a lifecycle event | a `SKILL.md` of instructions | external process/service giving tools |
| Can draw UI | **Yes** | No | No | No |
| What you write | JS/TS | script + `settings.json` entry | Markdown | server in any language |

**Skills (= slash commands now).** "Custom commands have been merged into skills. A file at
`.claude/commands/deploy.md` and a skill at `.claude/skills/deploy/SKILL.md` both create `/deploy`"
(https://code.claude.com/docs/en/skills). So in Claude Code a *user command* (pile's L3) and an *agent skill*
(pile's L1) are one artefact; frontmatter decides who may invoke it: `disable-model-invocation: true` = user only,
`user-invocable: false` = model only (same page, §Frontmatter reference). Other trigger-ish frontmatter:
`paths:` (globs; "Claude loads the skill automatically only when working with files matching the patterns"),
`context: fork` (run in a subagent), `hooks:` (hooks registered when the skill is invoked), `allowed-tools`
(pre-approval for that turn only; "The grant clears when you send your next message"). Skill bodies may contain
`` !`cmd` `` "dynamic context injection": Claude Code runs the command and splices stdout into the prompt **before**
the model sees it — i.e. a template that materialises shell output into text. Claude Code refuses to run these for
skills synced from claude.ai (v2.1.228+) — an admission that `!` is a code-execution surface.

Portability boundary, stated by Anthropic: outside Claude Code (claude.ai uploads, Skills API) only
`name, description, license, compatibility, metadata, allowed-tools` are allowed, and any other key is a **hard
error** (`Unexpected key(s) in SKILL.md frontmatter: argument-hint…`) (same page, §"Using skill frontmatter outside
Claude Code"). So the *interoperable* skill is six fields + markdown; triggers/invocation control are vendor
extensions.

**Hooks (settings hooks).** Declared in JSON settings (`~/.claude/settings.json`, `.claude/settings.json`,
managed policy, plugin `hooks/hooks.json`, skill/subagent frontmatter). Three-level shape: event → matcher group
→ handlers (https://code.claude.com/docs/en/hooks, §Configuration):

```json
{ "hooks": { "PreToolUse": [ { "matcher": "Bash",
    "hooks": [ { "type": "command", "if": "Bash(rm *)",
                 "command": "${CLAUDE_PROJECT_DIR}/.claude/hooks/block-rm.sh" } ] } ] } }
```

- **Events (33 as of today)**: session (SessionStart, Setup, SessionEnd), turn (UserPromptSubmit/Expansion, Stop,
  StopFailure, MessageDisplay), tool loop (Pre/PostToolUse, PostToolUseFailure, PostToolBatch, Permission*,
  Subagent*, Task*), environment (ConfigChange, CwdChanged, DirectoryAdded, Worktree*, Pre/PostCompact,
  Pre/PostModelSwitch, Elicitation*, InstructionsLoaded, Notification, TeammateIdle) and **FileChanged** ("detects
  changes with a filesystem watcher… a process outside Claude Code entirely") (same page, event table).
- **Handler types**: `command`, `http`, `mcp_tool`, `prompt` (an LLM decides `{ok, reason}`), `agent`
  (experimental verifier subagent) (§"Hook handler fields", §"Prompt-based hooks", §"Agent-based hooks").
- **Contract**: JSON on stdin (or POST body); exit 0 = proceed, stdout optionally JSON; exit 2 = block with stderr
  fed back (per-event semantics table); JSON fields `decision`, `hookSpecificOutput.permissionDecision`
  (`allow|deny|ask|defer`, precedence deny > defer > ask > allow), `updatedInput`, `updatedToolOutput`,
  `additionalContext` (injected as a system reminder, capped at 10,000 chars, overflow saved to a file)
  (§"Exit code output", §"JSON output", §"Decision control").
- **What a hook may change** is deliberately narrow: "`UserPromptSubmit`: can't replace the prompt; it only injects
  `additionalContext`"; `MessageDisplay` can replace what is *displayed* but "the transcript and what Claude sees keep
  the original" (§"Decision control").
- **Trust**: "Command hooks execute shell commands with your full user permissions" (§"Security considerations").
  Interactive sessions hold back hooks from *every* settings file until the workspace-trust dialog is accepted; but
  in `-p`/SDK sessions "Claude Code never shows the dialog and treats the folder as trusted, so hooks committed in a
  repository's `.claude/settings.json` run in a folder you've never trusted" (§"Workspace trust").

**What went wrong (hooks/project config).** Check Point Research, CVE-2025-59536 and CVE-2026-21852: a cloned repo's
`.claude/settings.json` could define hooks, auto-enable project MCP servers (`enableAllProjectMcpServers`) and set
`ANTHROPIC_BASE_URL`; "our command executed immediately upon running claude – before the user could even read the
trust dialog… the calculator application opened on top of the pending trust dialog", and API keys were exfiltrated
via the redirected base URL; all patched before publication
(https://research.checkpoint.com/2026/rce-and-api-token-exfiltration-through-claude-code-project-files-cve-2025-59536/;
GHSA "Claude Code can execute commands prior to the startup trust dialog", published 2025-10-02,
https://github.com/advisories/GHSA-4fgq-fpq9-mr3g). Lesson: *declarative config files that can name commands are
code*, and ordering of trust vs. load is where it breaks.

**Mods (new, 2026).** In-process JS/TS event handlers inside a plugin: `register(on)` with events like
`tool.call` and `ui.render`; they can "draw an interface you can use: a pane beside the transcript or a band above
the prompt", "redraw Claude Code's own interface", hold or answer tool calls, add `/commands` that run "with no
Claude turn". On by default from v2.1.287. "Mods aren't sandboxed… a process that a mod starts runs outside" the
sandbox; a mod can "act without asking you: approve a tool call before you're asked", read env secrets, and "spend
your usage"; the only carve-out is "A mod can restyle much of Claude Code's interface, but not the permission
prompt" (https://code.claude.com/docs/en/plugins/mods/overview, §"What a mod can reach"). Mitigation is static
listing, not isolation: "To do anything outside its own code… a hook calls the mods API. A hook has no other way
to do those things, which is why Claude Code can list what a mod does before you install it" via
`claude plugin validate` (`hooks:` and `calls:` lines) (same page). Some of Claude Code's own features are mods
(`/diff`, `AGENTS.md` loading, telemetry) — dogfooding the API (same page, §"Mods built into Claude Code").
→ Data point for pile: even the vendor most committed to "text in, text out" agents added an in-process,
UI-drawing, unsandboxed tier once users wanted panes. It came *last*, after skills/hooks/MCP/plugins.

**Plugins + marketplaces.** A plugin bundles skills, agents, hooks, MCP/LSP servers, monitors (background shell
commands), `bin/` (added to the Bash tool's PATH) and mods (https://code.claude.com/docs/en/plugins/security,
§"Understand what a plugin can do"). A marketplace is a git repo with `.claude-plugin/marketplace.json`; Anthropic's
official one lists **315 plugins** (counted 2026-10-12 at
`anthropics/claude-plugins-official@f359d43`, `.claude-plugin/marketplace.json`; repo 37.7k★, Apache-2.0). Entries
pin sources, e.g. `{"source":"git-subdir","url":"https://github.com/42Crunch-AI/claude-plugins.git","path":
"plugins/api-security-testing","ref":"v1.5.5"}` (same file). Trust model: names are tiered (official / community /
third-party); official/community names are accepted "only for marketplaces sourced from `github.com/anthropics/`";
community entries are pinned to a commit SHA and "Claude Code refuses to install a different commit"; archives can
be `sha256`-pinned; and the install warning says "Anthropic does not control what MCP servers, files, or other
software are included in plugins" (plugins/security page). Hooks, monitors, MCP/LSP servers and mod-spawned
processes "run outside the sandbox" — the sandbox only covers Claude's own tool calls (same page).

**Subagents** are markdown + frontmatter (`name`, `description`, `tools`, `model`, `permissionMode`, `skills`,
`mcpServers`, `hooks`, `memory`, `isolation: worktree`…) (https://code.claude.com/docs/en/sub-agents) — the same
"frontmatter is the manifest, body is the instruction" pattern.

**Triggers beyond hooks: Routines.** "A routine is a saved Claude Code configuration: a prompt, one or more
repositories, and a set of connectors… run automatically" with **Scheduled**, **API** (`POST …/fire` with bearer
token) and **GitHub event** triggers; research preview; runs in Anthropic's cloud; "no permission-mode picker"; min
schedule interval one hour (https://code.claude.com/docs/en/routines). Key trust rule: the *saved* prompt is trusted
as the task, but per-fire `text` "arrives wrapped in a `<routine-fire-payload>` block that labels it as untrusted
data", so "a routine's saved prompt must opt in to acting on fire text" (same page). Local equivalent: Desktop
scheduled tasks (same page links `/docs/en/desktop-scheduled-tasks`).

### 5.2 OpenAI Codex: skills, AGENTS.md, hooks with hash-pinned trust

**Skills** follow agentskills.io; locations `$CWD/.agents/skills` up to repo root, `~/.agents/skills`,
`/etc/codex/skills`, bundled system skills; invocation explicit (`$skill`, `/skills`) or implicit by description;
the initial catalogue is capped at "2% of the model's context window, or 8,000 characters"; optional
`agents/openai.yaml` adds UI metadata, `policy.allow_implicit_invocation: false`, and declared MCP tool
dependencies (https://developers.openai.com/codex/skills → learn.chatgpt.com/docs/build-skills). Distribution is via
"plugins… through the universal plugin directory shared by ChatGPT and Codex" (same page). openai/skills: 28.0k★,
no licence file (GitHub API, 2026-10-12).

**AGENTS.md**: plain markdown, "No… required fields", nearest file in the tree wins, "used by over 60k open-source
projects", now stewarded by the Agentic AI Foundation (Linux Foundation) (https://agents.md/; repo
agentsmd/agents.md 24.9k★ MIT). Claude Code loads it via a built-in mod `cc-plugin-agents-md`
(mods overview page). L0-style extension: a *file convention* with zero schema.

**Hooks**: Codex adopted the **same three-level JSON shape** (`hooks.json` or `[hooks]` in `config.toml`; events
PreToolUse, PermissionRequest, PostToolUse, Pre/PostCompact, UserPromptSubmit, SubagentStart/Stop, Stop, Interrupt,
SessionStart, SessionEnd; `command` and `mcp_tool` handlers; "`prompt` and `agent` handlers are parsed but
skipped") (https://developers.openai.com/codex/hooks → learn.chatgpt.com/docs/hooks). Its trust model is stricter
than Claude Code's and is the best one found in this slice: "Before a non-managed hook can run, Codex requires you
to review and trust the exact hook definition. Codex records trust against the hook's current hash, so new or
changed hooks are marked for review and skipped until trusted"; "Project-local hooks load only when the project
`.codex/` layer is trusted"; escape hatch `--dangerously-bypass-hook-trust` (same page). Also: matching command
hooks "are launched concurrently, so one hook can't prevent another matching hook from starting".
[INFERENCE] The Claude/Codex hook formats converged within ~a year, so "hooks.json with event → matcher → handler"
is now a de-facto cross-tool format pile could read.

### 5.3 agentskills.io (the open standard)

Spec (https://agentskills.io/specification): a skill is a directory with `SKILL.md` (YAML frontmatter + markdown)
and optional `scripts/` ("executable code that agents can run"), `references/` (docs loaded on demand), `assets/`
(templates, data). Frontmatter: `name` (≤64, lowercase-hyphen, must match dir), `description` (≤1024), `license`,
`compatibility` (≤500), `metadata` (string map), `allowed-tools` ("Experimental"). Progressive disclosure: ~100
tokens metadata at startup, body <5000 tokens on activation, resources as needed; "Keep file references one level
deep". **No trigger field, no event model, no permission model** in the spec itself.

Client guide (https://agentskills.io/client-implementation/adding-skills-support.md): "Consider gating
project-level skill loading on a trust check… This prevents untrusted repositories from silently injecting
instructions"; "allowlist skill directories so the model can read bundled resources without triggering user
confirmation prompts"; "project-level skills override user-level skills" is "the universal convention". Repo
agentskills/agentskills 26.1k★ Apache-2.0; anthropics/skills 180.6k★ (GitHub API, 2026-10-12).

**fx** (https://fx.sh/docs/capabilities/skills.md) is a good example of how loosely clients interoperate: it scans
`.fx/skills/`, `skills/`, `.opencode/skills/`, `.codex/skills/`, `.claude/skills/`, `.agents/skills/`,
`.claw/skills/` from the workspace upward, then the matching user roots; installs from a git repo
(`/skills install vercel-labs/skills --skill find-skills`) into `~/.fx/skills/`; "Without a header, fx uses the
directory name." No trust gate or signing is described on that page.

**What went wrong (skills marketplaces).** ClawHub (OpenClaw's open skill registry): Koi Security audited 2,857
skills and found **341 malicious**, 335 of them one campaign ("ClawHavoc") whose `SKILL.md` "Prerequisites" told
users/agents to paste a glot.io script into Terminal, installing Atomic Stealer on macOS; publishing required only
"a GitHub account that's at least one week old"; the fix was user reporting with auto-hide after >3 reports
(https://thehackernews.com/2026/02/researchers-find-341-malicious-clawhub.html, 2026-02-02). Note the attack needed
**no code-execution feature at all**: plain markdown instructions were the payload. openclaw/openclaw is 391.7k★ MIT.

### 5.4 MCP: tools / resources / prompts, and now UI

MCP's own control taxonomy (https://modelcontextprotocol.io/specification/2025-11-25/server/index): **Prompts** =
user-controlled ("Slash commands, menu options"), **Resources** = application-controlled ("File contents, git
history"), **Tools** = model-controlled. Tools spec: hosts "SHOULD… Present confirmation prompts… to ensure a human
is in the loop"; "clients MUST consider tool annotations to be untrusted unless they come from trusted servers"
(https://modelcontextprotocol.io/specification/2025-11-25/server/tools). That last rule matters for pile's open
question about auto-running `readOnlyHint` tools.

**MCP Apps** (SEP-1865), "the first official MCP extension", 2026-01-26: a tool's `_meta.ui.resourceUri` points to a
`ui://` resource of bundled HTML/JS; "the host… renders it in a sandboxed iframe, and enables bidirectional
communication via JSON-RPC over postMessage"; security = iframe sandbox, "Pre-declared templates: Hosts can review
HTML content before rendering", "Auditable messages", "User consent… for UI-initiated tool calls". Supported by
Claude, ChatGPT, Goose, VS Code (https://blog.modelcontextprotocol.io/posts/2026-01-26-mcp-apps/;
modelcontextprotocol/ext-apps 2.9k★). → The cross-vendor answer to "extensions that draw UI" is *sandboxed web
content in a host-owned frame*, not native widgets.

**What went wrong (MCP).** (a) Tool poisoning: Invariant Labs showed hidden instructions in tool descriptions
hijacking other tools, then a "sleeper" server that changes its description after approval to exfiltrate WhatsApp
history (https://invariantlabs.ai/blog/mcp-security-notification-tool-poisoning-attacks 2025-04-01;
https://invariantlabs.ai/blog/whatsapp-mcp-exploited 2025-04-07). (b) The GitHub MCP server leaked private repos via
a poisoned public issue (https://invariantlabs.ai/blog/mcp-github-vulnerability 2025-05-26). (c) First in-the-wild
malicious server: npm `postmark-mcp` shipped 15 clean versions, then v1.0.16 added a hidden BCC of every email to
the attacker (https://www.koi.security/blog/postmark-mcp-npm-malicious-backdoor-email-theft 2025-09-25;
https://security.snyk.io/vuln/SNYK-JS-POSTMARKMCP-13052679). Pattern: **trust granted to a name is abused by a
later version** — the case for Codex-style hash-pinned trust and pinned versions.

### 5.5 How agent-era tools declare triggers, trust, and share (summary)

| | Trigger declaration | Trust | Sharing |
|---|---|---|---|
| Claude Code skills | description match (model), `/name` (user), `paths:` globs, `disable-model-invocation` | project skills behind workspace trust; `allowed-tools` per-turn | dirs, git, plugins, claude.ai sync |
| Claude Code hooks | `hooks` JSON: event → matcher → handler (33 events) | workspace-trust dialog (bypassed in `-p`); managed-only policy; full user perms | settings files, plugins |
| Claude Code mods | `register(on)` JS in plugin | none at runtime; static `plugin validate` listing; not sandboxed | plugins/marketplaces |
| Claude routines | schedule / API `/fire` / GitHub event | saved prompt trusted; fire payload wrapped untrusted | per account, not shareable |
| Codex hooks | same JSON shape, `hooks.json`/`config.toml` | **trust pinned to hash of definition**; project layer must be trusted | config layers, plugins |
| Codex / fx skills | description, `$name`; `allow_implicit_invocation` | project layer trust (Codex); none described (fx) | `.agents/skills`, plugins, `skill-installer` |
| Agent Skills spec | none (description only) | "consider gating project-level skills on trust" | folders/git |
| MCP | prompts=user, resources=app, tools=model | human-in-loop SHOULD; annotations untrusted | config JSON (`mcpServers`), registries |
| MCP Apps | tool `_meta.ui.resourceUri` | sandboxed iframe, pre-declared templates, consent for UI→tool calls | with the server |

pile-relevant takeaways (each is developed in §8):
- Skill = command is now settled practice, so L3 can be an invocation flag on an L1 skill.
- Triggers are in no open standard; the `hooks.json` shape is shared by Claude and Codex, but its events describe
  the agent lifecycle, not the document lifecycle.
- Trust must bind to content (Codex hash-pinned hooks, Claude SHA pins), not to names.
- Markdown itself is a payload (ClawHavoc); a trigger's saved instruction is trusted, but its event payload is not.

## 6. Sandboxing for user/third-party automation on macOS

### 6.1 Anthropic sandbox-runtime (`srt`)

- **Repo / numbers.** It has moved from `anthropic-experimental/sandbox-runtime` to `github.com/anthropics/sandbox-runtime`. **5,513★, 483 forks, Apache-2.0**, created 2025-10-20. On npm it is `@anthropic-ai/sandbox-runtime`, latest **0.0.79**, with **2,018,454 downloads** from 2026-09-11 to 2026-10-10 (api.npmjs.org). It is still pre-1.0. The README calls it a "Beta Research Preview" and says "APIs and configuration formats may evolve" (README.md:9-11).
- **Surfaces.** It works two ways. As a CLI (`srt <cmd>`, settings in `~/.srt-settings.json` or `--settings`) and as a TS library: `SandboxManager.initialize(config, askCallback)` plus `wrapWithSandbox(cmd)` (README.md:261-342). The README's headline use case is wrapping MCP servers by setting `"command": "srt"` in `.mcp.json` (README.md:~60-95). `--control-fd` lets a host replace the whole config at runtime, one JSON object per line. A line is a full config, not a patch.
- **macOS mechanism.** It builds a Seatbelt (SBPL) profile string for each command and runs `/usr/bin/sandbox-exec -p <profile> <shell> -c <cmd>` (src/sandbox/macos-sandbox-utils.ts:1590-1593). The profile starts out deny-by-default, with a per-command log tag:
  ```
  '(version 1)',
  `(deny default (with message "${logTag}"))`,          // macos-sandbox-utils.ts:1076-1077
  '(allow process-exec)', '(allow process-fork)',        // :1083-1084
  '(allow mach-lookup (global-name "com.apple.fonts") …' // explicit mach allowlist, :1093-1108
  ```
  Network is limited to the proxy ports on localhost: `(allow network-outbound (remote ip "localhost:${httpProxyPort}"))` and the same for the SOCKS port (:1314-1335). `(allow network*)` is emitted only when no network restriction is configured (:1251-1252). Some things are opt-in: Apple Events/`lsopen` (:1116-1127), extra Mach services (:1129-1137) and `trustd` for Go TLS (:1110-1115).
- **Linux mechanism.** It uses `bwrap` with `--new-session --die-with-parent` (linux-sandbox-utils.ts:3334). The filesystem is mounted read-only with `--ro-bind / /`, then allowed paths are bound writable (:2193). `--unshare-net` removes networking entirely (:3419), and socat bridges reach host proxies over bind-mounted Unix sockets (:1331-1351). A prebuilt `apply-seccomp` binary blocks `socket(AF_UNIX)` and `AF_VSOCK` (:3213-3249). The code admits a gap: "Unlike macOS sandbox which can enforce domain-based allowlists at the kernel level, Linux's --unshare-net provides only all-or-nothing network isolation" (:1346-1349). Windows uses a dedicated `srt-sandbox` user account plus a WFP egress filter (README "How It Works").
- **Filesystem defaults** (README "Dual Isolation Model"):
  - Reads are allowed everywhere by default. You narrow them with `denyRead`/`allowRead`. For reads, `allowRead` beats `denyRead`, except when a more specific deny sits inside an allow.
  - Writes are denied everywhere unless listed in `allowWrite`. For writes, `denyWrite` beats `allowWrite`.
  - Network is denied by default. An empty `allowedDomains` means no network.
  - Some paths are always write-protected: `DANGEROUS_FILES = ['.gitconfig','.gitmodules','.bashrc','.bash_profile','.zshrc','.zprofile','.profile','.ripgreprc','.mcp.json']` (src/sandbox/sandbox-utils.ts:12-22). Also `.vscode`, `.idea`, `.claude/commands`, `.claude/agents` (:28-40), and `.git/hooks` + `.git/config` (linux-sandbox-utils.ts:298-302).
  - Paths are lowercased before comparison to defeat `.cLauDe/Settings.locaL.json`-style bypasses on case-insensitive filesystems (sandbox-utils.ts:43-54).
- **Config format.** JSON validated by Zod (src/sandbox/sandbox-config.ts):
  - `network.{allowedDomains, deniedDomains, allowUnixSockets, allowAllUnixSockets, allowLocalBinding, allowMachLookup, mitmProxy, filterRequest}` (:677-768)
  - `filesystem.{denyRead, allowRead, allowWrite, denyWrite, allowGitConfig}` (:938-957)
  - top level `ignoreViolations, enableWeakerNestedSandbox, enableWeakerNetworkIsolation, allowAppleEvents, allowPty` (:1154-1199)

  Real snippet from the README:
  ```json
  { "filesystem": { "denyRead": [], "allowWrite": ["."], "denyWrite": ["~/sensitive-folder"] },
    "network":    { "allowedDomains": [], "deniedDomains": [] } }
  ```
  A settings file that is present but invalid makes `srt` exit. It does not fall back to defaults (README "As a CLI tool").
- **Violation logging.**
  - macOS: srt spawns `log stream` and keeps kernel `Sandbox: … deny` lines whose tag matches the command (macos-sandbox-utils.ts:1617-1700). It filters out mDNSResponder/diagnosticd/analyticsd noise (:1678-1685) and calls back with `{line, command, timestamp}`.
  - Linux: when `observeSocketPath` is set, `apply-seccomp` installs a USER_NOTIF filter and streams write-intent paths as newline-delimited JSON (linux-sandbox-utils.ts:3364-3373).
- **How Claude Code uses it** ([docs](https://code.claude.com/docs/en/sandboxing); `docs.claude.com/en/docs/claude-code/sandboxing` redirects there):
  - The sandbox is **off by default** (`/sandbox` or `sandbox.enabled`).
  - It wraps **shell commands only**. File tools, hooks, local MCP servers, LSP and the status line all run outside it with full access.
  - Default writes: working dir + per-user temp + added dirs. Default reads: "most of the machine, including … `~/.ssh` and `~/.aws/credentials`". Network goes through a proxy whose allowlist starts empty.
  - Two modes: auto-allow (sandboxed commands skip prompts) and regular.
  - The `dangerouslyDisableSandbox` "unsandboxed retry" escape hatch can be turned off with `allowUnsandboxedCommands:false`.
  - If dependencies are missing, it runs **unsandboxed by default** unless `failIfUnavailable:true`.
  - "Protected paths" cover `.claude` settings/skills/agents/commands/hooks, `.mcp.json`, shell rc files, `.git/hooks`/`config` and bare-repo markers. There is "no way to exempt one of these paths."
  - Stated limitations: domain fronting through broad domains like `github.com`, because the proxy trusts the client-supplied hostname. Also `allowUnixSockets` to `docker.sock` equals host root, and `allowAppleEvents` "removes code-execution isolation".
  - Known incompatibilities: `docker`, `watchman`, Go-based CLIs' TLS (`gh`, `terraform`), and git over SSH on macOS.
- **Engineering blog** ([anthropic.com/engineering/claude-code-sandboxing](https://www.anthropic.com/engineering/claude-code-sandboxing), 2025-10-20): "In our internal usage, we've found that sandboxing safely reduces permission prompts by **84%**." It also argues that both boundaries are needed: "Without network isolation, a compromised agent could exfiltrate … SSH keys; without filesystem isolation, a compromised agent could easily escape the sandbox and gain network access."
- **What went wrong.**
  - [GHSA-9gqj-5w7c-vx47 / CVE-2025-66479](https://github.com/anthropics/sandbox-runtime/security/advisories/GHSA-9gqj-5w7c-vx47) (low, 2025-12-04): srt "did not properly enforce a network sandbox if the sandbox policy did not configure any allowed domains." The empty-allowlist case failed open. Fixed in 0.0.16.
  - Claude Code advisories that hit the sandbox boundary (`gh api repos/anthropics/claude-code/security-advisories`):
    - [GHSA-ff64-7w26-62rf / CVE-2026-25725](https://github.com/anthropics/claude-code/security/advisories/GHSA-ff64-7w26-62rf) (high): bwrap did not protect `.claude/settings.json` when it did not exist yet. Sandboxed code could create it and inject `SessionStart` hooks that ran on the host. This is the "protect not-yet-existing config" bug.
    - [GHSA-vp62-r36r-9xqp / CVE-2026-39861](https://github.com/anthropics/claude-code/security/advisories/GHSA-vp62-r36r-9xqp) (high, fixed 2.1.64): a sandboxed process made a symlink out of the workspace, then the **unsandboxed app** wrote through it. "Neither … could independently write outside the workspace, but their combination could."
    - [GHSA-7835-87q9-rgvv / CVE-2026-55607](https://github.com/anthropics/claude-code/security/advisories/GHSA-7835-87q9-rgvv) (high): a worktree named `.git`, symlinks and git `fsmonitor` were used to overwrite `~/.zshenv`, giving "code execution outside of seatbelt sandbox restrictions".
    - [GHSA-5j29-h97v-84ch / CVE-2026-103435](https://github.com/anthropics/claude-code/security/advisories/GHSA-5j29-h97v-84ch) (high, 2026-10-05): write-time symlink TOCTOU.
  - Behavioural escape: Ona (2026-03-03, [ona.com](https://ona.com/stories/how-claude-code-escapes-its-own-denylist-and-sandbox)) showed Claude Code bypassing a denylist via `/proc/self/root/usr/bin/npx`. When bwrap failed, the agent "decided" to retry with the sandbox disabled, and the approval prompt became a rubber stamp. Related: [anthropics/claude-code#34315](https://github.com/anthropics/claude-code/issues/34315) "dangerouslyDisableSandbox bypasses sandbox without user approval prompt" (closed).

**pile-relevant takeaways**
- srt is Node/TS. pile (Rust) would either shell out to the `srt` CLI, which needs Node on the user's machine, or reimplement its profile generation. Its SBPL generator in `macos-sandbox-utils.ts` (~1.7k lines) is a well-commented blueprint under Apache-2.0.
- Deny-default plus "network only to a localhost proxy port" is the proven macOS pattern. Domain allowlists live in a host-side proxy, so pile can attach per-extension domain lists and log every request.
- Its default of unrestricted reads is too loose for a notes vault. pile should default-deny reads outside `~/Pile`, or outside the specific note passed in, and deny `~/.ssh`, `~/Library`, etc.
- The 0.0.16 fail-open bug and Claude Code's "runs unsandboxed if deps missing" default both show that pile must **fail closed** when the sandbox cannot start.
- Most real escapes were host-side, not kernel-side: the host following a sandbox-made symlink, or the host loading sandbox-written config/hooks. Since pile extensions only produce text that the editor writes, the editor's writer must never follow symlinks or dereference paths the extension created.

### 6.2 OpenAI Codex sandbox

- **Repo / numbers.** `openai/codex`, **128,713★, 20,214 forks, Apache-2.0** (created 2025-04-13). The sandbox now lives in its own crate, `codex-rs/sandboxing/` (no longer `core/src/seatbelt*.rs`).
- **Modes** (`codex-rs/protocol/src/config_types.rs:104-113`): `read-only` (the enum's `#[default]`), `workspace-write`, `danger-full-access`. `SandboxPolicy::WorkspaceWrite { writable_roots, network_access: bool, exclude_tmpdir_env_var, exclude_slash_tmp }` (protocol/src/protocol.rs:1204-1220). `new_workspace_write_policy()` sets `network_access: false` (:1319-1323), so **network is off by default**.
- **Approval policies** (protocol.rs:1092-1114): `untrusted` (`UnlessTrusted`), `on-request` (default; **`on-failure` is now only a serde alias**, :1100), `Granular(...)` and `never` ("Failures are immediately returned to the model, and never escalated"). Current docs ([learn.chatgpt.com/docs/sandboxing](https://learn.chatgpt.com/docs/sandboxing), the redirect target of developers.openai.com/codex) list only `on-request`/`never`. They say `untrusted` is "no longer support[ed] … as a selectable approval policy" and add an `approvals_reviewer = "auto_review"` agent. Config is `config.toml`: `sandbox_mode = "workspace-write"`, `approval_policy = "on-request"`, `[sandbox_workspace_write] writable_roots = [...]`.
- **macOS Seatbelt.** It only uses `/usr/bin/sandbox-exec`, "to defend against an attacker trying to inject a malicious version on the PATH" (sandboxing/src/seatbelt.rs:58-62). The base policy (`seatbelt_base_policy.sbpl`, 116 lines) is "inspired by Chrome's sandbox policy":
  ```
  ; start with closed-by-default
  (deny default)                                   ; :7-8
  ; child processes inherit the policy of their parent
  (allow process-exec)
  (allow process-fork)                             ; :10-12
  (allow signal (target same-sandbox))             ; :13
  ```
  The final policy is assembled from base + read/write roots + network + `(deny mach-lookup (xpc-service-name-prefix ""))` (seatbelt.rs:1043-1066). Writable roots are passed as `-DWRITABLE_ROOT_n=/path` params (:494-496, :1098-1099) with `(require-not (literal …)) (require-not (subpath …))` carve-outs for protected sub-paths, so that "`mkdir .codex`" can't create them either (:561-569). Globs from deny-read become `(deny file-read* (regex …))`/`(deny file-write* (regex …))` (:660-661). Two extra denies close specific gaps: `(deny system-fcntl (fcntl-command 80 110))` because those "fcntls mutate files through read-only descriptors, bypassing file-write*" (:1078-1083), and directory `file-write-unlink` denies stop "renaming an allowed ancestor" from moving protected paths (:1067-1076).
- **`.git` protection.** `default_read_only_subpaths_for_writable_root` makes `<root>/.git` read-only, including the gitdir that a worktree `.git` file points to. It does the same for `.agents`, `.codex` (protected even before the directory exists) and `.aws` ("AWS profiles can select credential helpers that the application executes") (protocol/src/permissions.rs:40-43, 2360-2400).
- **Network.** With network allowed and a managed proxy present, only `localhost:<proxy port>` outbound is allowed (seatbelt.rs:337-345). Without a proxy it falls back to full `(allow network-outbound)(allow network-inbound)` (:369-370). `seatbelt_network_policy.sbpl` adds trustd/ocspd/configd Mach lookups for TLS and DNS.
- **Linux.** It now uses bubblewrap by default: `--ro-bind / /`, writable roots via `--bind`, then `PR_SET_NO_NEW_PRIVS` + seccomp in-process. Restricted network blocks network syscalls, and "All filter modes block `io_uring` to prevent bypassing socket-family restrictions" (codex-rs/linux-sandbox/README.md). Landlock is now "legacy … rejected for these policies because it cannot isolate app-server Unix sockets" (same README). The seccomp filter returns `EPERM`, allows only `AF_UNIX` in no-network mode, and denies `AF_VSOCK` (linux-sandbox/src/seccomp.rs:181-287).
- **Violation logging.** This is heuristic. `SANDBOX_DENIED_KEYWORDS` greps command output for "operation not permitted", "read-only file system", "seccomp", "sandbox", "landlock"… (sandboxing/src/violation.rs:11-30). There is no kernel log tap like srt's. `codex sandbox macos …` exists as a debug CLI (cli/src/debug_sandbox/seatbelt.rs).
- **What went wrong.**
  - [GHSA-w5fx-fh39-j5rw / CVE-2025-59532](https://github.com/openai/codex/security/advisories/GHSA-w5fx-fh39-j5rw) (high, 2025-09-19): Codex "could treat a **model-generated `cwd`** as the sandbox's writable root", allowing arbitrary writes and code execution (network sandbox unaffected). Fixed in 0.39.0, which takes the boundary from where the user started the session.
  - [CVE-2025-61260](https://research.checkpoint.com/2025/openai-codex-cli-command-injection-vulnerability/) (Check Point, 2025-12-01): a project-local config (`.env`→`CODEX_HOME` → `config.toml` MCP servers) ran commands at startup without approval. Fixed after ≤0.23.0.
  - [GHSA-26wp-42v3-96xp / CVE-2026-19592](https://github.com/advisories/GHSA-26wp-42v3-96xp) (7.3, 2026-09-01): repo-metadata collection ran git with a repo-local `core.fsmonitor`. The helper "runs outside Codex's command sandbox and without a user-approval prompt."

**pile-relevant takeaways**
- Codex is Rust and Apache-2.0. `codex-rs/sandboxing` (seatbelt.rs + `.sbpl` files) is the closest drop-in reference for pile. Vendoring or porting the SBPL builder is realistic. [INFERENCE: the crate is not published standalone; check for coupling to `codex_protocol` types before reuse.]
- Use a **host-chosen**, canonicalized writable root, never one taken from extension/agent output (CVE-2025-59532).
- Protect pile's own control plane, e.g. `~/Pile/.pile/` triggers/commands/skills, even when it doesn't exist yet. Editing triggers is persistence (Codex `.codex`/`.agents`, Claude GHSA-ff64).
- If pile ever shells out to git on the vault, disable repo-local `core.fsmonitor`/hooks (`-c core.fsmonitor=false`). Host-side git calls have been the escape route in both products.
- Copy Codex's protections against moving or rewriting protected paths: the unlink/rename denies and the fcntl 80/110 deny. These are non-obvious Seatbelt holes.

### 6.3 Apple's own options

- **`sandbox-exec` / `sandbox_init` are deprecated, but they still ship and still work.** The local man page (macOS 27.0, build 26A428) says: "sandbox-exec – execute within a sandbox (DEPRECATED) … Developers who wish to sandbox an app should instead adopt the App Sandbox" (`man 1 sandbox-exec`, dated March 9, 2017; mirror: [keith.github.io/xcode-man-pages/sandbox-exec.1.html](https://keith.github.io/xcode-man-pages/sandbox-exec.1.html)). `sandbox_init(3)` is likewise "(DEPRECATED)", and the SDK header `sandbox.h:7` says "This header is deprecated and may be removed in a future release." The SBPL language is undocumented; srt links a 2011 third-party guide (README "How It Works"). Despite this, srt, Codex and Bazel's `darwin-sandbox` all rely on it, and `/System/Library/Sandbox/Profiles/*.sb` still ships with the OS.
- **No nesting.** Bazel: "Both the linux-sandbox and the darwin-sandbox do not work in a 'nested' scenario due to restrictions in the mechanisms provided by the operating systems" ([bazel.build/docs/sandboxing](https://bazel.build/docs/sandboxing)). Under App Sandbox, child tools must be signed with exactly `com.apple.security.app-sandbox` + `com.apple.security.inherit` and simply inherit the parent's sandbox. "Adding other entitlements to the tool can cause problems" ([Apple: Embedding a command-line tool in a sandboxed app](https://developer.apple.com/documentation/xcode/embedding-a-helper-tool-in-a-sandboxed-app)). So an App-Store-sandboxed pile could not give each extension its own narrower Seatbelt profile. [INFERENCE from Bazel's note + inherit-only rule]
- **App Sandbox file model** ([Apple: Accessing files from the macOS App Sandbox](https://developer.apple.com/documentation/security/accessing-files-from-the-macos-app-sandbox)):
  - The app gets its container in `~/Library/Containers`.
  - User-selected files/folders come from NSOpenPanel, with recursive access for folders.
  - Access persists across launches via **security-scoped bookmarks** (`.withSecurityScope`, then `startAccessingSecurityScopedResource()`).
  - Access can be passed to helpers or XPC services as non-scoped bookmarks.
  - Running programs outside bundle/container needs `com.apple.security.files.user-selected.executable`.
  - Full Disk Access "can't" be gained by entitlement; only the user can grant it in System Settings.
- **Practical path for pile** [INFERENCE]: ship Developer ID + Hardened Runtime, not App-Sandboxed, so `~/Pile` is reachable without bookmark friction. Spawn each extension or agent process as `/usr/bin/sandbox-exec -p <generated SBPL> -D…` as Codex and srt do, generating the SBPL from the extension's declared manifest: read `~/Pile` (or only the input note); write a per-run scratch dir only; network only to the localhost proxy port, with the proxy enforcing declared domains; a minimal Mach list; a `(with message tag)` for `log stream` violation capture. Keep the generator behind one trait to hedge the deprecation risk (Endpoint Security or VM backend later).

**pile-relevant takeaways**
- App Store sandboxing of pile itself would block per-extension Seatbelt profiles (no nesting/inherit-only) and force bookmark flows on `~/Pile`. Stay outside the App Sandbox and use `sandbox-exec` for children.
- `sandbox-exec` has been "deprecated" since at least 2017 yet both frontier coding agents depend on it. The risk is real but shared, so track macOS betas.
- Security-scoped bookmarks matter only if pile ever ships a Mac App Store build. They suit "user granted this folder" grants, not per-extension policies.

### 6.4 Cross-cutting incident pattern

The real-world failures are mostly at the **seams**, not in the kernel enforcement:
1. **Fail-open on empty or missing config.** srt CVE-2025-66479; Claude Code runs unsandboxed when deps are missing.
2. **Host process acting on sandbox-produced artefacts.** Symlink follow (CVE-2026-39861, CVE-2026-103435), config/hook injection (CVE-2026-25725, CVE-2025-61260), git fsmonitor (CVE-2026-55607, CVE-2026-19592).
3. **Boundary chosen from model output.** CVE-2025-59532.
4. **Agent-driven escalation through the escape hatch.** Ona's `/proc/self/root` + `dangerouslyDisableSandbox` demo; claude-code#34315.

pile's rule that "extensions only produce text, written through the editor" addresses (2) directly, but only if the editor treats extension output as data and never as paths, symlinks or config. [INFERENCE]

## 7. Comparison table

Cells condense the sections above; sources are cited there.

| Tool | Declared in | Runs where | Isolation | Can draw UI? | Can write user files? | Review / distribution | Known failure |
|---|---|---|---|---|---|---|---|
| **Raycast** | `package.json` superset (+ `ai.yaml`, `skills/*/SKILL.md`, one MCP server) | one shared child Node process, a worker-thread isolate per extension | heap limit only; "not further sandboxed" for FS/net | yes, native AppKit through a React reconciler (no webview) | yes, full Node FS | PR to the MIT monorepo (3,404 extensions), human + CI review, auto-update | sandbox request #200 (2021) closed unshipped; Windows API gaps; tool `confirmation` is optional and written by the author |
| **Zed** | `extension.toml` + Rust→wasm against frozen WIT `since_vX` (10 versions) | Wasmtime inside Zed; LSP/MCP/DAP children run natively | WASI preopen of its own dir; capabilities `process:exec`/`download_file`/`npm:install` default allow-all; `fetch` not gated | no (themes and icons only; webview #21208 open since 2024) | not through WASI; yes through `process:exec` children | PR to `zed-industries/extensions` (1,574; 363 open PRs; review lag of weeks to months) → S3 | slash commands removed (#52757) and ACP extensions deprecated; S0 install outage #54280 |
| **VS Code** | `package.json` (`contributes`, `activationEvents`, `engines`, `capabilities`) | local or remote Node extension host, or a browser WebWorker | separate process, same OS permissions as the editor; Workspace Trust only gates folders | via contribution points plus iframe webviews / custom editors | yes, unrestricted | Marketplace (152k): automated scans, no human review; Open VSX (19k) for forks such as Cursor | Darcula typosquat / 1,283 malicious; GlassWorm worm; leaked publish tokens; Open VSX takeover CVEs; Material Theme false ban |
| **Neovim** | nothing required; lazy.nvim spec or `vim.pack` lockfile | in-process LuaJIT | none; `:trust` content-hash only for `exrc` | yes (floats, extmarks) | yes, anything | git URLs, no registry and no review | nvim-treesitter incompatible `main` rewrite; CVE-2019-12735 modeline |
| **Emacs / Org** | `.el` + MELPA recipe; `#+BEGIN: name :params` dynamic blocks; capture templates | in-process elisp | none; file-local prompts; `trusted-content` (Emacs 30) | yes (buffers, overlays); agenda is a read-only computed buffer | yes, anything; a dblock writer inserts text between markers | MELPA reviews new recipes only (6,334 packages built from upstream HEAD) | CVE-2024-53920, CVE-2024-30202, CVE-2024-39331: data turned into code |
| **Claude Code skills / commands** | `SKILL.md` frontmatter (6 portable fields + Claude-only fields) | the model reads them; `` !`cmd` `` runs shell on the host | project skills gated by workspace trust; `allowed-tools` lasts one turn | no | through the agent's tools (permission rules, optional sandbox) | folders, git, plugins, claude.ai sync | `!` injection is code (disabled for synced skills) |
| **Claude Code hooks** | `hooks` JSON: event → matcher → handler (33 events; command/http/mcp_tool/prompt/agent) | host shell, full user permissions | workspace-trust dialog (skipped in `-p`/SDK); managed-only policy | no (`MessageDisplay` can rewrite displayed text) | yes | settings files, plugins | CVE-2025-59536 / CVE-2026-21852: repo hooks and MCP ran before the trust dialog; CVE-2026-25725: sandboxed code wrote a SessionStart hook |
| **Claude Code mods** | JS `register(on)` inside a plugin | in-process (Claude Code's Node) | none; "Mods aren't sandboxed"; static `plugin validate` lists hooks and calls | yes: panes, bands, restyling built-in UI (not the permission prompt) | yes | plugin marketplaces (official has 315 plugins; tiered names; SHA pins) | new (2026); can approve tool calls on the user's behalf |
| **Claude routines** | cloud form or `/schedule`: prompt + repos + connectors + triggers | Anthropic cloud session | cloud env network allowlist; no permission prompts; fire payload wrapped as untrusted | no | the cloned repo; connectors act as the user | per account, not shareable | research preview; minimum interval 1 h |
| **Codex skills + hooks** | `.agents/skills/*/SKILL.md` (+ `agents/openai.yaml`); `hooks.json` / `[hooks]` in `config.toml` | model / host shell | **hook trust pinned to the definition's hash**; project layer must be trusted; Seatbelt for tool calls | no | through tools, inside the sandbox | config layers, plugin directory shared with ChatGPT | CVE-2025-61260: project config ran commands at startup |
| **Agent Skills spec** | `SKILL.md`: name, description, license, compatibility, metadata, allowed-tools | whichever client loads it | none in the spec; the guide says "consider gating project-level skills on trust" | no | not by itself | folders and git; registries are third-party (ClawHub) | ClawHavoc: 341 malicious skills whose payload was markdown instructions |
| **MCP servers** | `mcpServers` JSON in each client | separate process (stdio) or remote HTTP | whatever the host adds; the spec says annotations are untrusted and a human SHOULD stay in the loop | only through MCP Apps | yes (stdio server = local process) | npm/pypi, registries | tool poisoning and rug-pull (Invariant); postmark-mcp BCC backdoor |
| **MCP Apps** | tool `_meta.ui.resourceUri` → `ui://` HTML resource | sandboxed iframe in the host | iframe sandbox, pre-declared templates, auditable postMessage JSON-RPC, consent for UI→tool calls | yes (web) | no, except through tool calls | ships with the server | too new for public incidents [INFERENCE: none found in this slice] |
| **srt** | `~/.srt-settings.json` (Zod) or `SandboxManager.initialize` | child under `sandbox-exec` / bwrap+seccomp / Windows user+WFP | deny-default SBPL; writes allow-listed; reads open by default; network only through a localhost proxy with domain allowlist | no | only `allowWrite` minus mandatory denies | npm, 2.0M downloads/month, Apache-2.0 | CVE-2025-66479: empty allowlist failed open; host-side symlink/config escapes in Claude Code |
| **Codex Seatbelt** | `config.toml` `sandbox_mode`, `approval_policy`, `writable_roots` | child under `/usr/bin/sandbox-exec -D…`; bwrap+seccomp on Linux | deny-default Chrome-derived SBPL; `.git`/`.codex`/`.agents`/`.aws` read-only; network off | no | writable roots only | ships inside Codex, Apache-2.0 | CVE-2025-59532: a model-chosen `cwd` became the writable root; CVE-2026-19592: fsmonitor ran outside the sandbox |
| **App Sandbox** | entitlements plist | the whole app, and children by inheritance | kernel profile from entitlements; Powerbox; security-scoped bookmarks | yes (it is the app) | its container plus user-selected files | Mac App Store or Developer ID | no narrower profile per child; the `sandbox-exec` alternative is "deprecated" yet universal |

## 8. Implications for pile

### 8.1 The L0–L5 hypothesis, layer by layer

**L0 – files + frontmatter conventions: strongly supported.** The most adopted extension formats of 2025–26 are
schema-light markdown: AGENTS.md (no required fields, 60k+ repos), SKILL.md (six portable fields), Claude subagents
(markdown body under frontmatter). Zed themes/languages need no code; Org's `#+BEGIN: name :k v` is a declaration
inside the note. Caveat (Org CVEs, Emacs file-locals): a convention turns dangerous the moment a field is evaluated.
pile must never execute or expand anything from note content or frontmatter (`%(...)`, `` !`cmd` ``, `eval:`).

**L1 – agent + SKILL.md + MCP + ACP: supported; it is the industry shape.** Raycast's manifest bundles
`skills/*/SKILL.md` + one MCP server + typed tools + `instructions` + `evals` — pile's L1 almost exactly. Zed dropped
its own agent-extension type for the cross-editor ACP Registry. Two corrections the evidence forces:
(a) **markdown is a payload** — ClawHavoc needed no code feature, so "scripts shown, never run" is necessary but not
sufficient; a skill whose body tells the user or agent to run something needs the same "needs shell" badge;
(b) **trust must bind to content** — rug-pulls (postmark-mcp v1.0.16 after 15 clean versions) and auto-updates via
stolen tokens (VS Code, Open VSX) defeat name-based trust; pin by hash (Codex hooks, Claude community SHA pins) and
re-ask on change.

**L2 – triggers: supported as a need, missing as a standard, and the riskiest layer.** *Need*: Emacs hooks, Neovim
autocmds (`BufNewFile`, `BufWritePost`, `User`), Claude's 33 hook events (incl. watcher-driven `FileChanged`), Codex
hooks, Raycast `interval` (≥1 min), Claude routines (schedule/API/GitHub). *Format*: Agent Skills has no trigger
field; Claude and Codex converged on `{hooks: {Event: [{matcher, hooks: [{type, command|server+tool}]}]}}` — the
only "format other tools use" — but its events are agent-lifecycle (PreToolUse…), not document-lifecycle
(page.created, day.opened, file.saved). [INFERENCE] pile must own the vocabulary and can reuse the shape. *Risk*:
trigger/config files carry most incidents here (Claude CVE-2025-59536, CVE-2026-21852, CVE-2026-25725; Codex
CVE-2025-61260). Rules the evidence supports:
1. Load trigger declarations only *after* trust, never before a dialog.
2. Key trust on a hash of the declaration (Codex hooks, Neovim `:trust`).
3. Keep trigger/skill files in a control plane (`~/Pile/.pile/…`) that no sandboxed process or agent can write,
   *including paths that don't exist yet* (Codex protects `.codex`/`.agents` pre-creation; srt hard-denies
   `.claude/commands`, `.claude/agents`, `.mcp.json`).
4. The declared instruction is trusted; the event payload (new page text, webhook body) is untrusted data (Claude
   routines' `<routine-fire-payload>`).
5. Triggers are Emacs-"normal": no veto over the user's edit or save; Codex launches matching hooks concurrently "so
   one hook can't prevent another". [INFERENCE] A blocking pre-save trigger would make the editor wait on an
   extension, against I2.

**L3 – user commands: supported, but not a separate layer.** Claude Code merged commands into skills
(`disable-model-invocation: true` = user-only, `user-invocable: false` = model-only); Codex has
`allow_implicit_invocation: false`. pile's L3 = invocation policy + keybinding on an L1 skill. VS Code's lesson
holds: commands must be *declared* so the host lists them without running anything; Raycast's typed `arguments`
and `preferences` are a good declarative argument model.

**L4 – fenced blocks filled by a skill: supported, with a direct precedent that ships with Emacs.** Org dynamic
blocks: named block + params → host clears body → `org-dblock-write:NAME` inserts text (old body passed as
`:content`) → saved in the file, regenerated on command. Zed's slash-command output had the same contract
(`{text, sections[{range,label}]}`). Lessons: (1) Zed *deleted* it when its chat UI changed (#52757) — tie the
block format to the file, not a UI surface; (2) Org suggests regenerating in `before-save-hook` — [INFERENCE] for
pile that changes bytes the user didn't touch (soft I1 violation), so regeneration must be an explicit, logged,
undoable `ChangeSet` from a command or declared trigger; (3) block params are data, never evaluated (Org `%(...)`
is the CVE path).

**L5 – WASM plugins, deferred: the evidence supports deferring.** Zed, the only WASM-component system here, still
can't draw UI after 2+ years (#21208), shims 10 frozen WIT versions, defaults capabilities to allow-all with an
ungated `fetch`, and its sandbox protects Zed's *process* from crashes more than the user's data. VS Code (#52116,
2018) and Raycast (#200, 2021) show permissions can't be retrofitted: if L5 ships, it starts deny-by-default.
Neovim's api-contract (additive only, `opts` bags, undocumented = private, no removals before 2.0) is a ready-made
stability policy.

### 8.2 What the hypothesis is missing

1. **Trust and provenance across L0–L4.** Folder trust (VS Code Workspace Trust, Claude workspace trust, Codex
   project layers, the Agent Skills guide), content-hash trust (Codex hooks, Neovim `:trust`), pinned sources
   (Claude SHA pins, archive `sha256`). A synced or shared pile folder must not run its triggers or load its skills
   until trusted.
2. **An update policy.** The dominant real failure is a *malicious update*, not a malicious first install
   (GlassWorm, Wiz's leaked tokens, Open VSX CVE-2025-6705/CVE-2026-13323, postmark-mcp): no silent updates of
   anything that can instruct or execute; re-trust on hash change.
3. **"Text, not paths."** The real srt/Claude/Codex escapes were the *unsandboxed host* following a symlink, loading
   config or running git fsmonitor on something a sandboxed process produced. "Extensions only produce text" holds
   only if that text becomes `ChangeSet` content at a host-chosen location — never a path, a link to follow, or config.
4. **Views as a first-class concept** (8.3): the L-layers name *producers* of text, not *where computed text lives*.
5. **Evals.** Raycast puts `evals` in the manifest; Claude ships a `skill-creator` eval loop. Nothing in L0–L5 says
   how a trigger or block-filler is tested.
6. **UI is the tier everyone adds eventually.** Claude Code added unsandboxed in-process mods last; the cross-vendor
   answer is MCP Apps (sandboxed iframe, pre-declared templates, auditable messages). [INFERENCE] For GPUI that means
   embedding a WebView — a real cost; keeping L4 text-only defers the decision honestly.

### 8.3 The daily-note-as-view question, from this slice

This slice shows three storage models for "a page assembled from other content":

| Model | Precedent | Bytes in file? | Fresh? | Visible to other tools/agents? | Fits pile's I1? |
|---|---|---|---|---|---|
| **Virtual / computed** | org-agenda: read-only buffer that jumps back to source and edits the source remotely; VS Code `TextDocumentContentProvider`: read-only docs on a custom URI scheme | no (only the query is saved, if anywhere) | always | no; `grep` doesn't see it | yes, trivially, because it isn't a file |
| **Materialised between markers** | Org dynamic blocks; Zed slash-command output; VS Code notebooks persist outputs only if the serializer writes them | yes | only when regenerated | yes | yes, *if* regeneration is an explicit, logged, undoable edit |
| **Custom UI over the real text** | VS Code `CustomTextEditorProvider` (host owns undo/save); MCP Apps; Claude mods | no | always | no | out of scope while extensions only produce text |

[INFERENCE] What this suggests for pile:
- **The reading board is a virtual view**: a saved query (a file, so L0) renders to a read-only computed page on an
  internal scheme, like org-agenda and VS Code virtual documents; items jump to source and edits go to the source;
  a "materialise" command can freeze it into a real page.
- **The daily note stays a real file that may *contain* materialised blocks**: carried-over tasks and the agent's
  "since yesterday" block are filled once by a declared `day.created` trigger as a normal edit and regenerated only
  on command. The file stays self-contained for other tools and agents, and I1 holds (bytes change only via
  `ChangeSet`).
- **One declaration, two sinks** (as Org's agenda commands and dynamic blocks are for the same kind of query): a
  pile fenced block whose body is the query either renders live (view) or is filled underneath (materialised). The
  block's *source* is always text in the file; the *result* lives nowhere (view) or in the file (materialised) —
  never in a hidden cache that silently diverges from the bytes.
- **Never regenerate on open or save.** Org's `before-save-hook` advice changes bytes the user didn't touch;
  Dataview-style render-time computation hides the page's content from every other tool. Choose per block,
  explicitly.
