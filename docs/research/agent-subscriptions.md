# Using a Claude or ChatGPT subscription for pile's agent

Research for a discussion with Sahil, 2026-10-26. No product code or PLAN changes. Pile citations are `file:line` at
`0130ddd`. oh-my-pi (omp) is cited from its installed source, version 17.4.2, under
`~/.bun/install/global/node_modules/@oh-my-pi/`, shortened to `pi-ai/…`, `pi-catalog/…` and `pi-coding-agent/…`.
Clones are cited as `~/ref/<repo>/…`. `[gh]` means `https://raw.githubusercontent.com/openai/codex/main/<path>`, read
2026-10-26; that repo's latest release is `rust-v0.164.0` (2026-10-23). Every web page was checked on 2026-10-26.
`[INFERENCE]` marks a conclusion I didn't observe. No credential file or keychain item was opened and no token was
printed; I only checked that such files exist (§6).

> Sahil, 2026-10-26: "people running agents locally aren't as popular as people who would request for it to reuse
> their existing Claude / Codex subscription, which requires us to take a look at how oh-my-pi handles Claude proxy /
> Codex and its auth."

**Decided with Sahil, 2026-10-26:**
- Pile should let people sign in easily with whatever they already pay for, eventually: Claude Code, ChatGPT,
  OpenRouter and others.
- **ChatGPT first** (through SIWC, §5), **Claude later**. Sahil uses omp with Claude himself and isn't worried about
  that route for his own use; revisit it then.
- **Deferred for now:** building ChatGPT sign-in (started and stopped the same day; no code kept).
- **Later:** using existing harnesses such as Claude Code as the backend for threads.
- Pile stays open source (Sahil: "I think"); a LICENSE file is still to be added once he confirms.

## Summary

| Question | Answer |
|---|---|
| How omp uses a Claude plan | omp runs its own OAuth login with **Claude Code's client id**. It then makes each request look like Anthropic's own Claude runtime (Cowork / Claude Code): the user agent, `x-app: cli`, Stainless headers, a beta list, a billing header with an `xxHash64` "cch" attestation over the body, a Claude-Code-shaped `metadata.user_id`, the Agent SDK identity line as `system[1]`, a `_` prefix on tool names and a 64k output cap. omp's changelog calls this a "stealth fingerprint" and "cloaking". omp already sent Claude Code headers on OAuth requests before then (`pi-ai/CHANGELOG.md:4731`); it stepped the disguise up on 2026-01-10, the day after Anthropic's crackdown, and has tracked Claude Code since (§1.1–1.2). |
| How omp uses a ChatGPT plan | omp runs its own OAuth with the **Codex CLI's client id** (browser on `localhost:1455`, or a device code). It sends Responses requests to `chatgpt.com/backend-api/codex` with `store:false`, its own instructions, and `originator: pi`, so it does not claim to be Codex (§1.3–1.4). |
| omp's "proxy" | `omp auth-gateway` listens on `127.0.0.1:4000` and serves `/v1/messages`, `/v1/chat/completions` and `/v1/responses` from omp's credential pool. Requests go through the same impersonation path. It is backed by `omp auth-broker` on `:8765` (§1.6). |
| The tools' own sign-in | Claude Code signs in through Anthropic's flow and keeps its tokens in the macOS keychain. Codex signs in with ChatGPT and keeps `~/.codex/auth.json` or the keyring. Both can be run by another app as a child process: `claude -p --output-format stream-json`, the Claude Agent SDK, `codex app-server`, the Codex SDK, or the ACP adapters `claude-agent-acp` and `codex-acp`. In every one of these, the tool signs in and calls the provider itself, and the host never sees a token (§2). |
| What Anthropic allows | **Forbidden:** a third-party app offering Claude.ai login, or "collect[ing], stor[ing], or intermediat[ing]" Claude.ai tokens. Anthropic has **enforced** this: spoofing safeguards and bans in Jan 2026, legal requests to OpenCode in Feb 2026, and OpenClaw cut off in Apr 2026. **Allowed:** "an end user … signing in to the unmodified Claude Code binary with their own Claude subscription, including where a platform hosts Claude Code". On Oct 7, 2026, Anthropic said "you can still use the Claude Agent SDK, `claude -p`, and third-party apps with your subscription limits". Its Agent SDK page still says third parties may not offer "claude.ai login or rate limits" for their products unless approved (§3). |
| What OpenAI allows | **Allowed since 2026-09-29: Sign in with ChatGPT (SIWC) with plan usage.** It uses dynamic client registration, a loopback redirect and `api.openai.com/v1/responses`. Open-source and locally hosted apps can use it without asking. Paid or remotely hosted apps fill in an interest form. Using **Codex's own client id or Codex's stored login** is not sanctioned: OpenAI says app-server auth "has never been permitted for commercial or hosted services", while existing local and open-source apps "can continue". Zed and omp still do this (§3). |
| Recommendation | (1) **"Continue with ChatGPT" via SIWC** inside pile's own agent loop, on the Mac and then the iPhone. (2) **"Claude Code on this Mac"**: pile runs the user's own, unmodified, signed-in `claude` and never touches its tokens. It is Mac-only, and should ship to others only after Anthropic confirms in writing. (3) OpenRouter (zero retention) stays the private choice and the only Claude route on the iPhone. **Never** omp-style Claude OAuth, and never reading the CLIs' stored credentials (§5). |

## 1. How oh-my-pi does it

### 1.1 Claude Pro/Max: sign-in

**Client id**
- `pi-ai/src/registry/oauth/anthropic.ts:12-13` holds the client id base64-encoded. It decodes to `9d1c250a-e61b-44d9-88ed-5944d1962f5e`.
- That is **Claude Code's** public OAuth client. obsidian-smart-composer uses the same id in plain text and calls it `CLAUDE_CODE_CLIENT_ID` (`~/ref/obsidian-smart-composer/src/constants.ts:18`).

**Endpoints, redirect and scopes**
- Authorize: `https://claude.ai/oauth/authorize`. Token: `https://api.anthropic.com/v1/oauth/token`. Bootstrap: `/api/claude_cli/bootstrap` (`anthropic.ts:14-18`).
- Redirect: `http://localhost:54545/callback` (`:19-20`). It falls back to pasting the code or the redirect URL (`callback-server.ts:103-104,505-522`).
- Scopes: `org:create_api_key user:profile user:inference user:sessions:claude_code user:mcp_servers user:file_upload` (`:21-25`).
- Only the claude.ai endpoint grants `user:inference`. The `platform.claude.com` flow issues console tokens without it (`:21-23`; changelog 15.8.0, `pi-ai/CHANGELOG.md:2183`).

**PKCE and the authorize request**
- A 96-byte verifier with an S256 challenge (`pkce.ts:5-17`).
- Authorize params: `code=true`, `client_id`, `response_type=code`, `redirect_uri`, `scope`, `code_challenge`, `code_challenge_method=S256` and `state` (`anthropic.ts:216-237`).

**Code exchange**
- A JSON POST with `grant_type=authorization_code`, `client_id`, `code`, `state`, `redirect_uri` and `code_verifier` (`:240-271`).
- It accepts `code#state` pastes (`:241-250`).
- Account and organization come from the token response, or from the bootstrap call using the `claude-code/<ver>` user agent (`:141-176`).

**Refresh**
- The same token URL with `grant_type=refresh_token` (`:301-346`).
- The refresh sends `anthropic-beta: oauth-2025-04-20` and `User-Agent: anthropic-sdk-typescript/0.94.0 userOAuthProvider`, "CC sends these on refresh" (`:316-320`).
- Expiry is stored 5 minutes early (`:281,342`).
- A login lives about **30 days**: rotation doesn't extend it, and the token endpoint then returns `invalid_grant: "Refresh token expired"`. omp found this against production in June 2026 (`anthropic-constants.ts:1-12`).

### 1.2 Claude Pro/Max: requests

**Identity constants**
- In `pi-ai/src/providers/claude-code-fingerprint.ts:11-20`: `claudeCodeVersion = "2.1.220"`, and the user agent `claude-cli/2.1.220 (external, claude-desktop)` ("Cowork's `claude-desktop` inference entrypoint").
- The same file sets the tool prefix `_`, the identity line "You are a Claude agent, built on Anthropic's Claude Agent SDK." and a 64,000-token output cap.

**Headers** (OAuth branch of `buildAnthropicHeaders`, `pi-ai/src/providers/anthropic.ts:308-327`)
- `Authorization: Bearer <access>`
- `anthropic-version: 2023-06-01`
- `anthropic-dangerous-direct-browser-access: true`
- `x-app: cli`
- `X-Claude-Code-Session-Id`
- `x-client-request-id`
- The Stainless SDK headers, pinned to Cowork's Linux runtime (`:522-532`)
- The URL gains `?beta=true` (`:2017`).

**Beta flags**
- Agent requests carry `claude-code-20250219`, `interleaved-thinking-2025-05-14`, `thinking-token-count-2026-05-13`, `context-management-2025-06-27`, `prompt-caching-scope-2026-01-05`, `mid-conversation-system-2026-04-07` and `advanced-tool-use-2025-11-20`.
- They add `effort-2025-11-24` when thinking and `fallback-credit-2026-06-01` (`:158-207`).
- `context-1m-2025-08-07` is never sent. "Subscription credentials have no long-context credit balance, so Anthropic hard-429s ('Usage credits are required for long context requests')" (`:192-196`).

**System prompt**
- `system[0]` is a billing block: `x-anthropic-billing-header: cc_version=2.1.220.<3 hex>; cc_entrypoint=claude-desktop; cch=<5 hex>;`.
- The 3 hex are a SHA-256 over a salt, three characters of the first user message and the version. "Matches CC's computeFingerprint" (`:558-573`).
- `cch` is `xxHash64(body, 0x4d659218e32a3268)` masked to 20 bits, patched into the serialized body just before it is sent (`:575-636`).
- `system[1]` is the identity line, and the caller's prompt follows (`:2894-2915`).
- It is skipped only for `claude-3-5-haiku` (`:3306`).

**Other shaping**
- `metadata.user_id` is a Claude-Code-shaped JSON id or a `user_<64 hex>_account_<uuid>_session_<uuid>` "cloaking" id (`:638-757`).
- Tool names get the `_` prefix (`:758-776`).
- `max_tokens` is clamped to 64k "where the wire fingerprint must match" (`:3424-3428`).
- Requests go through `coworkFetch`, which keeps header order and uses HTTP/1.1 (`pi-ai/src/stream.ts:86-89`, `cowork-fetch.ts:185-186`).

**History in omp's changelog** (`pi-ai/CHANGELOG.md`)

| Date | Version | Change | Line |
|---|---|---|---|
| 2026-01-10 | 4.0.0 | Tool names mapped to "Claude Code's exact tool names (Read, Write, Edit, Bash, Grep, Glob)" | 4729-4732 |
| 2026-03-01 | 13.4.0 | "cloaking user ID", the billing header, TLS options for `api.anthropic.com` | 3582-3588 |
| 2026-06-02 | 15.8.0 | The `cch` attestation; the system blocks rebuilt to match Claude Code's block count, because the old layout "fingerprinted the caller" | 2176-2181 |
| 2026-06-08 | 15.10.4 | "Updated the Anthropic OAuth stealth fingerprint to track Claude Code 2.1.165" | 2038 |
| 2026-07-30 | 17.2.1 | "Anthropic OAuth requests now reproduce Cowork's current `claude-desktop` request profile" | 309 |

So the method is impersonation that has to follow every Claude Code release. The provider has said it detects this
(§3.1).

### 1.3 ChatGPT/Codex: sign-in

**Client id**
- `app_EMoamEEZ73f0CkXaXp7hrann` (`pi-ai/src/registry/oauth/openai-codex.ts:13`).
- This is OpenAI's **Codex CLI** client (`[gh] codex-rs/login/src/auth/manager.rs:1784`). Zed (`openai_subscribed.rs:38`, fetched from zed main) and smart-composer (`src/constants.ts:10`) use it too.

**Endpoints, scope and redirect**
- Authorize: `https://auth.openai.com/oauth/authorize`. Token: `https://auth.openai.com/oauth/token`.
- Scope: `openid profile email offline_access api.connectors.read api.connectors.invoke` (`:14-18`).
- Redirect: `http://localhost:1455/auth/callback`, a fixed port. OpenAI accepts any localhost port at authorize but returns 403 at the token step if the port isn't on the client's allow-list (`:143-151`; changelog 15.2.4, `:2476`). Codex's own allow-list is 1455 and 1457 (`[gh] login/src/server.rs:77-79`).

**PKCE and the authorize request**
- PKCE with S256.
- Extra params: `id_token_add_organizations=true`, `codex_cli_simplified_flow=true` and `originator` (`:114-135`).

**Code exchange, refresh and account**
- The code exchange and refresh are form-encoded (`:172-224`, `:342-384`).
- `chatgpt_account_id`, email and `chatgpt_plan_type` come from the JWT claim `https://api.openai.com/auth` (`:60-76`).

**Device-code flow**
- `/api/accounts/deviceauth/usercode`, then the user visits `auth.openai.com/codex/device`, then omp polls (`:22-29`, `:248-337`; changelog `:2481`).

### 1.4 ChatGPT/Codex: requests

**Base URL and headers**
- Base `https://chatgpt.com/backend-api` with path `/codex/responses`. The client version is pinned to `0.144.1` (`pi-catalog/src/wire/codex.ts:5-10,43-46`).
- Headers (`pi-ai/src/providers/openai-codex-responses.ts:4243-4303`):
  - `Authorization: Bearer`, `chatgpt-account-id`, and a residency header for region-pinned workspaces.
  - `OpenAI-Beta: responses=experimental` (or `responses_websockets=2026-02-06`).
  - `originator: pi` (`codex.ts:40`). This differs from the Anthropic path: omp names itself here.
  - `version`, plus `session_id` / `conversation_id` / `x-client-request-id`.
  - Optional Codex turn metadata.
- An `x-oai-attestation` hook mirrors Codex's own device attestation. It runs only if the host installs one (`:279-304`).

**Request body** (`pi-ai/src/providers/openai-codex/request-transformer.ts:381-517`)
- `store: false` and `stream: true` are forced (`:387-388`).
- `include` always has `reasoning.encrypted_content`, so history can be replayed statelessly (`:509-511`).
- `max_output_tokens` is deleted (`:513-514`).
- omp sends **its own** instructions as `instructions` or developer messages (`:397-452`). The Codex backend doesn't require Codex's prompt.

**Rate limits**
- Headers `x-codex-{primary,secondary}-{used-percent,window-minutes,reset-at}` (`pi-ai/src/providers/openai-codex/response-handler.ts:52-61`).

### 1.5 Storage, refresh, multiple accounts

**Storage**
- One SQLite file, `agent.db`, under `~/.omp/agent` (`pi-utils/src/dirs.ts:751-754`).
- The directory is created `0700` and the file chmodded `0600` (`pi-ai/src/auth/sqlite-credential-store.ts:511,532`).
- omp never reads Claude Code's or Codex's stored logins. A grep of `pi-ai/src` and `pi-coding-agent/src` for `.credentials.json`, `Claude Code-credentials`, `.codex/auth.json` and `claudeAiOauth` finds nothing.

**Refresh**
- Refresh runs under a durable per-credential lease, so concurrent omp processes don't race a rotating token (`auth-storage.ts:445-448,2442-2491`).
- A dead grant (`invalid_grant`, revoked) disables the row and emits `credential_disabled` (`:569-571,5075-5079`).

**Multiple accounts**
- omp ranks **several subscription accounts** per provider. It rotates to a sibling credential when one hits its usage limit: "smart multi-account selection" (changelog 13.3.14, `:3638`), and "switch to a sibling credential via `markUsageLimitReached`" (`:2293`).
- OpenAI's SIWC terms name "rotating accounts, or otherwise bypassing usage limits" as prohibited (§3.2).

### 1.6 The "proxy"

**`omp auth-gateway`**
- A "forward-proxy server that lets less-trusted clients … make provider API calls without ever seeing the access token" (`pi-coding-agent/src/cli/auth-gateway-cli.ts:1-14`).
- It binds `127.0.0.1:4000` (`pi-ai/src/auth-gateway/types.ts:23-24`).
- Routes: `/v1/chat/completions`, `/v1/messages`, `/v1/responses`, `/v1/models` and `/v1/usage` (`pi-ai/src/auth-gateway/server.ts:1-19`).
- Every request takes the translate path. The passthrough was removed because "it bypassed … the Anthropic Claude-Code OAuth system-prompt prefix injection" (`:79-82`).

**`omp auth-broker`**
- The credential vault the gateway reads from. It binds `127.0.0.1:8765` (`pi-ai/src/auth-broker/types.ts:174-175`).
- Remote login is possible over ssh (`auth-broker-cli.ts:215-225,380-390`).

So any OpenAI- or Anthropic-format client can point at omp and spend a Claude plan, including pile through its custom
endpoint setting. The impersonation then happens inside omp. See §7 for what pile's labels would say about that.

### 1.7 Rate limits and errors

**Usage**
- `GET https://api.anthropic.com/api/oauth/usage` with a Claude Code beta list and user agent (`pi-ai/src/usage/claude.ts:22-32`).
- Usage is parsed from `five_hour` / `seven_day` and generic `limits[]`. "As of 2026-07-02 the legacy per-model weekly buckets … are permanently null" (`:93-100,144-148`).
- Usage is also read from `anthropic-ratelimit-unified-<window>-utilization|reset` headers (`:179-183`).

**Errors**
- `usage_limit_reached`, `usage_not_included`, `quota … exceeded`, "out of credits" and similar mean the credential must be switched, not retried (`pi-ai/src/error/rate-limit.ts:274-276`).
- They are no longer retried as transient (changelog `:2064`, `:3191`).

## 2. The tools' own auth, and running them from another app

### 2.1 Codex CLI

**ChatGPT sign-in** (`[gh] codex-rs/login/src/server.rs`)
- Issuer `https://auth.openai.com`. Port 1455, with fallback 1457 kept "in sync with the Codex CLI Hydra redirect URI allow-list" (`:76-79`).
- Redirect `http://127.0.0.1:<port>/auth/callback` (`:200`).
- Authorize params (`:582-607`): scope `openid profile email offline_access api.connectors.read api.connectors.invoke`, `id_token_add_organizations=true`, `codex_cli_simplified_flow=true`, `originator`.
- The default originator is `codex_cli_rs` (`[gh] login/src/auth/default_client.rs:42`).

**API-key token exchange**
- After a browser login, Codex also tries a best-effort token exchange `id_token → openai-api-key` (`:1024-1055`, `:448-452`).

**Device code**
- `/api/accounts/deviceauth/usercode` and `…/token`, with a 15-minute limit (`[gh] login/src/device_code_auth.rs`).

**Storage**
- `$CODEX_HOME/auth.json`, default `~/.codex`.
- Fields: `auth_mode`, `OPENAI_API_KEY`, `tokens{id_token, access_token, refresh_token, account_id, oauth_provenance}` and `last_refresh`, among others (`[gh] login/src/auth/storage.rs:47-73`).
- Written `0600`, not atomically (`:233-240`).
- `cli_auth_credentials_store = file | keyring | auto | ephemeral`; the keyring service is "Codex Auth" (`:256`).

**Refresh**
- Refresh when the access JWT expires within 5 minutes, or `last_refresh` is older than 8 days (`[gh] login/src/auth/manager.rs:214-215,3318-3328`).
- On a 401: reload from disk, then refresh.
- These errors need a fresh sign-in: `invalid_grant`, `refresh_token_expired`, `refresh_token_reused` and `refresh_token_invalidated` (`:1706-1773`).
- The only cross-process locking is "guarded reload". OpenAI's own CI page warns that a shared file breaks when "another machine or concurrent job rotated the token first" (<https://developers.openai.com/codex/auth/ci-cd-auth>).

**API-key mode**
- `codex login --with-api-key`, or the env vars `CODEX_API_KEY` / `OPENAI_API_KEY` / `CODEX_ACCESS_TOKEN`.
- `forced_login_method = "chatgpt" | "api"` (`manager.rs:987-989,1525-1615`).

**Requests in ChatGPT mode**
- Endpoint: `https://chatgpt.com/backend-api/codex/responses`, over SSE or WebSocket.
- Headers: `ChatGPT-Account-ID`, `originator`, `session-id`, and `x-codex-turn-state` and friends.
- Body: `store: false`, `include: ["reasoning.encrypted_content"]`.
- 429 `usage_limit_reached` carries `plan_type` and `resets_at` (`[gh] codex-api/src/api_bridge.rs:192-233`).

**Ways to run it from a host**

| Surface | How it works |
|---|---|
| `codex exec --json` | Read-only sandbox by default |
| `codex app-server` | JSON-RPC over stdio. Has `account/login/start` (`chatgpt`, `chatgptDeviceCode`, `apiKey`, `chatgptAuthTokens`), `account/read` and `account/rateLimits/read`, and `thread/*` / `turn/*` |
| TS SDK | Spawns `codex exec --experimental-json` |
| Python SDK | Drives app-server |
| `codex mcp-server` | Removed |

- Each release is a single native binary. The macOS arm64 tarball is 101.8 MB; the npm package unpacks to 363 MB (§6).
- Sandbox knobs for a notes folder: `sandboxPolicy` `readOnly` with `readableRoots`; approval `never`; `--ignore-user-config`; `features.shell_tool=false` [not tested].

### 2.2 Claude Code

**Login and storage**
- Claude Code signs in with `claude auth login`, which opens Anthropic's own flow. `--console` gives API billing instead of the subscription.
- Tokens live in the macOS keychain, with `~/.claude/.credentials.json` as the fallback (<https://code.claude.com/docs/en/authentication>).
- On this Mac the keychain item `Claude Code-credentials` and `~/.claude/.credentials.json` both exist (existence checked only).

**Detecting a login**
- `claude auth status --json` reports `loggedIn`, `authMethod` (`claude.ai`), `apiProvider` and `subscriptionType`, plus email and org. It exits 1 when signed out (<https://code.claude.com/docs/en/cli-reference>). Measured at 0.64 s (§6).

**Running it from a host**
- Print mode: `claude -p` with `--input-format stream-json --output-format stream-json`.
- Tools: `--tools ""|"Read,Grep,…"`, `--allowedTools`, `--disallowedTools`, `--permission-prompt-tool` and `--permission-prompts none`.
- Context: `--mcp-config` with `--strict-mcp-config`, `--append-system-prompt`, `--setting-sources`, and `--resume` / `--session-id`.
- `--restricted` keeps Claude Code to managed settings, no command tools and the working directories (same page).

**`--bare` does not work with a subscription**
- "bare mode doesn't use your subscription login … never reads OAuth credentials or the system keychain" (<https://code.claude.com/docs/en/headless>).
- So a subscription run loads the user's own setup unless the host turns it off with flags: their `CLAUDE.md`, hooks, plugins and MCP servers.

**Can a third party reuse a Claude Code login?**
- Only by running Claude Code itself (§3.1).
- Reading the keychain item or `.credentials.json` is exactly the "collect, store, or intermediate" that Anthropic forbids.
- It would also race Claude Code's rotating refresh token. If pile refreshed, the user's Claude Code would be signed out [INFERENCE from §1.1's rotation and §2.1's `refresh_token_reused`].

### 2.3 The ACP adapters and SDKs

**claude-agent-acp** (`~/ref/claude-code-acp`, npm `@agentclientprotocol/claude-agent-acp`)
- The checkout is 0.89.1; npm today is 0.97.0. It is a TypeScript wrapper over `@anthropic-ai/claude-agent-sdk` (`package.json:2,6,68-69`).
- It needs Node ≥ 22. It runs the SDK's **bundled** native `claude` binary, unless `CLAUDE_CODE_EXECUTABLE` names the user's own (`src/acp-agent.ts:1852-1881`).
- It has no OAuth of its own. `initialize` advertises two `terminal` auth methods: `claude-ai-login` (args `--cli auth login --claudeai`) and `console-login` (`:2686-2700`).
- The host runs that command in a terminal and reconnects. This follows ACP's Terminal Authentication RFD, stabilized 2026-08-20 (`~/ref/acp-spec/docs/rfds/auth-methods.mdx`).
- It reports the signed-in account and plan with `_auth/status_update` and never shows a token. I measured all of this live (§6).

**Host controls in `session/new._meta`**
- `disableBuiltInTools`, and `claudeCode.options.{tools, allowedTools, disallowedTools, settingSources, model, …}` (`:1391-1447,9619-9673`).
- `systemPrompt` as a string replaces the prompt; as an object it is the preset with `append`.
- Permission prompts become ACP `session/request_permission`. Built-in tools run inside Claude Code, not through the client's `fs/*`.

**codex-acp** (`~/ref/codex-acp`, Rust 0.16.0)
- It embeds `codex-core` and `codex-login` and shares Codex's store (`src/codex_agent.rs:77-82`).
- Auth methods: `chatgpt` (runs Codex's login server in-process), `codex-api-key` and `openai-api-key` (`:463-535,847-892`).
- Distributed as a native binary and an npm wrapper. Development moved to `agentclientprotocol/codex-acp`, built on app-server (`README.md:3-8`).

**pi-acp** (`~/ref/pi-acp`)
- An ACP adapter for the `pi` agent, not omp. Its only auth method is `pi_terminal_login`; the user configures `pi` separately (`src/acp/auth.ts:12-37`, `README.md:42-49`).

**ACP from Rust**
- `agent-client-protocol` 3.3.0 can spawn an agent over stdio and act as the client. Dropping the connection kills the agent's whole process group (`~/ref/acp-rust-sdk/src/agent-client-protocol/src/acp_agent.rs:126-137,304-318`).
- This is the crate `PLAN-v0-agent-platform.md` §8 already lists.

**GitHub Copilot SDK** (credible, different subscription)
- Official SDKs, including **Rust** (`github-copilot-sdk`), drive the Copilot CLI over JSON-RPC (<https://github.com/github/copilot-sdk>).
- An app may sign users in with **its own GitHub OAuth App** and spend their Copilot subscription; GitHub's docs list "SaaS applications building on top of Copilot" (<https://docs.github.com/en/copilot/how-tos/copilot-sdk/auth/authenticate>).
- The Rust SDK doesn't bundle the CLI.

### 2.4 How others offer "use your subscription"

| Product | Claude plan | ChatGPT plan | Notes |
|---|---|---|---|
| **Zed** | "No direct Zed LLM provider path". Claude Pro/Max goes through Claude Agent (ACP) or Claude Code in a terminal (<https://zed.dev/docs/ai/use-an-existing-subscription>) | Own "ChatGPT Subscription" provider: Codex CLI client id, `localhost:1455/1457`, `originator=zed`, `chatgpt.com/backend-api/codex`, keychain, refresh 5 min early (`crates/openai_subscribed/src/openai_subscribed.rs:35-41,1046-1105`, main as of 2026-10-23) | Login for ACP agents is terminal auth. For `claude-login` it watches the output for "Login successful" (`~/ref/zed-agent/crates/agent_ui/src/conversation_view.rs:2413-2470`) |
| **obsidian-copilot** 4.0.14 | Runs the user's own `claude` through the Agent SDK. Sign-in is `claude auth login --claudeai`, status `claude auth status --json`. "Anthropic models, billed to your Claude Code subscription. Runs the claude CLI already on your machine." (`src/agentMode/backends/claude/descriptor.ts:206-207`) | `codex-acp` with `codex login`. "OpenAI models, billed to your ChatGPT subscription." (`codex/descriptor.ts:96-97`) | The agent is desktop-only. Claude gets `allowedTools: Read, Glob, Grep, LS` plus a permission bridge |
| **obsidian-smart-composer** 1.2.9 | Its own OAuth with Claude Code's client id (`src/constants.ts:18-34`), injecting "You are Claude Code, Anthropic's official CLI for Claude." (`:33`) | Its own OAuth with Codex's client id, `originator=obsidian-smart-composer` | Warns in its README: "reports of **Claude accounts being banned or restricted** … Use at your own risk" (`README.md:32-38`). Subscriptions refused on mobile. "Not under active development" |
| **claudian** 2.3.17 | Agent SDK with the user's `claude` | `codex app-server` over stdio | `isDesktopOnly: true` (`manifest.json:9`) |
| **OpenCode** | Removed Claude Pro/Max after "anthropic legal requests" (Feb 2026) | ChatGPT login since Jan 2026 | Copilot is a formal GitHub partnership (<https://github.blog/changelog/2026-01-16-github-copilot-now-supports-opencode>) |
| **OpenClaw** | Runs the user's `claude`; "never reads, persists, refreshes … the native login tokens" (<https://docs.openclaw.ai/providers/anthropic>). Subscription use through it was cut off on 2026-04-04 | SIWC launch partner (<https://techcrunch.com/2026/09/29/openais-latest-features-take-direct-aim-at-the-app-store-model>) | |
| **agent-second-brain** 3.0.3 | Types into one interactive `claude` in tmux to avoid `claude -p` | n/a | Its reason, "Since June 15, 2026, headless `claude -p` runs bill against a separate paid Agent SDK credit" (`README.md:28`), is **wrong**: Anthropic paused that change on June 15 (§3.1) |
| **omp** | Own OAuth plus impersonation (§1) | Own OAuth with Codex's client id, `originator: pi` | Multi-account rotation; a local gateway |

## 3. What the providers allow

Labels: **allowed** means written permission. **Tolerated** means not permitted in writing but acknowledged or not
enforced. **Forbidden** means a written prohibition. **Enforced** means forbidden, with action taken.

### 3.1 Anthropic

**Forbidden in writing**
- Claude Code's legal page (<https://code.claude.com/docs/en/legal-and-compliance>, "Authentication and credential use"):
  - "**OAuth authentication** is intended exclusively for purchasers of Claude Free, Pro, Max, Team, and Enterprise subscription plans and is designed to support ordinary use of Claude Code and other native Anthropic applications."
  - "Anthropic does not permit third-party developers to offer Claude.ai login into their own applications, or to route requests through Free, Pro, or Max plan credentials on behalf of their users. Moreover, developers may not collect, store, or intermediate Claude.ai credentials or session tokens — sign-in to a Claude account must complete through Anthropic's own flow."
  - Developers, "including those using the Agent SDK, should use API key authentication".
  - "Anthropic reserves the right to take measures to enforce these restrictions and may do so without prior notice."
- Agent SDK overview (<https://code.claude.com/docs/en/agent-sdk/overview>): "Unless previously approved, Anthropic does not allow third party developers to offer claude.ai login or rate limits for their products, including agents built on the Claude Agent SDK."
- Consumer Terms, effective Oct 8 2025 (<https://www.anthropic.com/legal/consumer-terms>):
  - Users may not "access the Services through automated or non-human means, whether through a bot, script, or otherwise", except via an API key "or where we otherwise explicitly permit it".
  - "You may not share your Account login information … or Account credentials with anyone else."

**Allowed in writing**
- The same legal page does not "prevent an end user from signing in to the unmodified Claude Code binary with their own Claude subscription, including where a platform hosts Claude Code".
- Running Claude Code inside a product "requires agreeing to our Commercial Terms of Service". The binary "must not be modified", its auth methods may not be removed, and "Customers may not pay for, resell, or intermediate Claude usage".
- Naming: you can "accurately say, in plain text, that your product … runs Claude Code", but not put the name in your own product or feature name.
- Help Center, Oct 7 2026 (<https://support.claude.com/en/articles/15036540-use-the-claude-agent-sdk-with-your-claude-plan>): "You can still use the Claude Agent SDK, `claude -p`, and third-party apps with your subscription limits."

**Enforced**
- **2026-01-09.** People using a Claude subscription inside OpenCode started getting "This credential is only authorized for use with Claude Code". Claude Code's Thariq Shihipar: "Yesterday we tightened our safeguards against spoofing the Claude Code harness after accounts were banned for triggering abuse filters from third-party harnesses using Claude subscriptions" (<https://aicodingdaily.com/article/claude-code-restricts-subscription-access-opencode>, quoting his post). He also said third-party harnesses "generate unusual traffic patterns without any of the usual telemetry that the Claude Code harness provides" (The Register, 2026-02-20, <https://www.theregister.com/2026/02/20/anthropic_clarifies_ban_third_party_claude_access/>).
- **2026-02-19.** Anthropic clarified the legal page. OpenCode removed Claude Pro/Max support, with the commit citing "anthropic legal requests" (same article).
  - The page then read: "Using OAuth tokens obtained through Claude Free, Pro, or Max accounts in any other product, tool, or service — including the Agent SDK — is not permitted" (quoted by The Register).
  - Today's page no longer has that sentence. It has the "unmodified Claude Code binary … where a platform hosts Claude Code" allowance instead. I found no changelog for the change.
- **2026-04-04.** Claude subscribers were cut off from OpenClaw, with "extra usage" required, and Anthropic said it would extend this to all third-party harnesses (<https://thenextweb.com/news/anthropic-openclaw-claude-subscription-ban-cost>).

**Billing, unsettled**
- 2026-05-14: Anthropic announced a separate monthly "Agent SDK credit" ($20 Pro / $100 Max 5x / $200 Max 20x) for ACP, `claude -p` and SDK usage.
- 2026-06-15: paused. "For now, ACP usage, `claude -p`, the Claude Agent SDK, and third-party apps … continue to work with Claude subscriptions", and Anthropic will give advance notice of any change (<https://zed.dev/blog/anthropic-subscription-changes>, update of 2026-06-16; Help Center above).

**What this means for pile**

| What pile could do | Status |
|---|---|
| omp's method (own OAuth with Claude Code's client id, plus a disguised wire) | **Forbidden and enforced**, and it deliberately evades detection |
| Reading Claude Code's stored login | **Forbidden** |
| Running the user's own Claude Code as Claude Code | **Allowed**, with the Commercial Terms condition |
| Using Claude Code as the engine under pile's own agent and persona | **Tolerated** (billing pages acknowledge third-party apps), but it sits close to "offer … rate limits for their products … unless previously approved" [INFERENCE]. Anthropic's legal page invites exactly this question through "contact sales" |

### 3.2 OpenAI

**Sign in with ChatGPT: allowed** (terms dated 2026-09-29, <https://openai.com/policies/sign-in-with-chatgpt-terms/>)
- What the terms require:
  - "Use your app's own name … Do not impersonate OpenAI, another application, or another open-source project."
  - Tokens only "through OpenAI's supported sign-in flow".
  - "Any persistent storage of Authentication Tokens must be local and under the user's control".
  - "Requests must originate from the user's local runtime".
  - "Connected application only … Do not provide general-purpose API access for other tools".
  - "**No charge.** Users must be able to use their ChatGPT plan through SIWC without paying you or upgrading to a paid version of your application."
- Prohibited: "Creating multiple accounts, splitting usage, rotating accounts … Pooling … sharing … Authentication Tokens".
- Who can use it without asking: "These docs explain ChatGPT plan usage for open-source and locally hosted apps. If you're interested in offering it in a paid or remotely hosted app, complete the interest form" (<https://developers.openai.com/siwc/token-sharing-open-source>).
- Users: "Go, Plus, or Pro" for commercial apps; "Supported open-source tools remain available to all ChatGPT users". Users can set a weekly cap per app (<https://help.openai.com/en/articles/20001542-using-your-chatgpt-plan-in-other-apps-and-sites>).
- Launch partners included Devin, Notion, Vercel, T3 and OpenClaw (TechCrunch, above).

**The SIWC flow**
- Registration (<https://developers.openai.com/siwc/token-sharing-open-source/sign-in>):
  - `client_id=dynamic_agent_client` on first sign-in, plus `agent_name_hint` (the app's real name) and a per-device `ext_agent_host_id` (`urn:uuid:…`).
  - The callback returns an issued `oaiapp_…` client id, which you keep.
  - Authorize at `https://auth.openai.com/api/accounts/authorize`.
  - Redirect: `http://127.0.0.1:<any port>/auth/callback`; "Do not substitute with `localhost`".
  - Scopes `openid profile email offline_access resource.invoke chatgpt.tokens.use.direct`, with `resource=https://api.openai.com/v1`.
  - PKCE S256 plus a nonce.
- Exchange and refresh go to `…/api/accounts/oauth/token` with no secret.
- You must validate the ID token against JWKS and check for `chatgpt.tokens.use.direct`.
- Tokens: access 1 h; refresh 30 days, rotating, with "no fixed limit" on renewals (<https://developers.openai.com/siwc/token-sharing-open-source/token-reference>).
- Refreshes for one session must be serialized, and sign-out revokes the token (<https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions>).
- Inference (<https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference>, <https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations>):
  - `POST https://api.openai.com/v1/responses`; "do not point it at ChatGPT's `backend-api` endpoints".
  - `store: false`, `stream: true`, history sent in `input`.
  - Function and custom tools are supported. `max_output_tokens`, `temperature`, `metadata`, `user`, `previous_response_id` over HTTP, hosted MCP and file search are not.
  - Models come from `GET /v1/models`.
- Errors: `subscription_sharing_usage_limit_exceeded` (429), `…_user_not_eligible` (403), `…_unsupported_capability` (400) and others (<https://developers.openai.com/siwc/token-sharing-open-source/errors-and-recovery>).
- UI rules: the button says **Continue with ChatGPT**, and the app shows **Using ChatGPT plan** with a **Manage usage** link near the composer (<https://developers.openai.com/siwc/ui-ux-guidelines>).
- Status: these pages are labelled "preview".

**Codex's client id or Codex's login in another app: tolerated, not allowed**
- <https://developers.openai.com/codex/app-server>, "Auth endpoints": "If you've built a local or open-source application using Codex app-server authentication, you can continue using it, though we recommend migrating to Sign in with ChatGPT … App-server authentication has never been permitted for commercial or hosted services."
- Before SIWC, OpenAI's Thibault Sottiaux publicly endorsed third-party harnesses using Codex subscriptions (The Register, above).
- I found no enforcement.
- [INFERENCE] A new app showing Codex's consent screen is hard to square with SIWC's "do not impersonate … another application".

**Reading `~/.codex/auth.json`: not permitted**
- OpenAI says to "treat `~/.codex/auth.json` like a password" (<https://developers.openai.com/codex/auth/ci-cd-auth>).
- The Terms of Use bar sharing credentials (<https://openai.com/policies/row-terms-of-use/>).
- Racing Codex's refresh signs the user out of Codex (§2.1).

**Data**
- For a personal plan, "If you use Codex on a personal ChatGPT plan, Improve the model for everyone also applies to your Codex tasks" (<https://help.openai.com/en/articles/7730893-data-controls-faq>).
- The SIWC pages say nothing about training or retention [UNVERIFIED which policy applies].

### 3.3 Others, briefly

**Google: forbidden and enforced**
- "Directly accessing the services powering Gemini CLI … using third-party software … is a violation" (`~/ref/gemini-cli/docs/resources/tos-privacy.md:10-14`).
- Bans followed in Feb 2026, then a recertification form (<https://github.com/google-gemini/gemini-cli/discussions/20632>).

**GitHub Copilot: allowed through the Copilot SDK** (§2.3).

## 4. Options for pile

Pile today:
- One request builder, chat-completions SSE, OpenRouter pinned to zero-data-retention endpoints (`crates/pile-agent/src/endpoint.rs:1-9,115,179`).
- A sans-IO loop with read-only tools (`PLAN-v0-ask.md` §3, §8).
- The key is in the keychain on the Mac and the iPhone (`PLAN-roadmap.md:121-123`).
- Setup on first ⌘L offers only OpenRouter (`crates/pile/src/agent.rs`, `Setup`).
- The ACP slot is designed but comes after step 1 (`PLAN-v0-agent-platform.md` §7).

| Option | User effort | Account / ToS risk | Dependability | Privacy | Pile's agent and tools | iPhone | Build and maintain [INFERENCE] | Who does it |
|---|---|---|---|---|---|---|---|---|
| **a1** OAuth with Claude Code's client id (omp) | Low: one browser sign-in | **Forbidden, enforced, bans.** pile would be the party breaking the terms | Breaks with each Claude Code release; omp re-tracks fingerprints monthly | Consumer terms: retention 30 days, or 5 years with training on (<https://code.claude.com/docs/en/data-usage>) | Pile's own loop, but must wear Claude Code's prompt and tool naming | Would work | Medium to build, high to keep up, plus legal exposure | omp, smart-composer (warns of bans) |
| **a2** OAuth with Codex's client id (Zed, omp) | Low | Tolerated for existing local/OSS apps; "never permitted for commercial"; consent screen says Codex | Unofficial `backend-api` wire, already changed several times (WebSocket, lite, attestation hook) | ChatGPT personal data controls apply to Codex tasks | Pile's own loop with Responses wire | Fixed `localhost:1455` redirect; on iPhone [INFERENCE] needs an in-app listener | Medium | Zed, omp, smart-composer |
| **a3** **SIWC** (OpenAI's sanctioned OAuth) | Low: "Continue with ChatGPT", no install | **Allowed** for open-source or locally hosted apps; paid → interest form; pile must not charge for it | Documented, versioned public API, but "preview" | Not ZDR; data policy not stated for SIWC [UNVERIFIED] | **Pile's own loop, own prompt, own read-only tools** as function tools; Responses API | Tokens on device; sign-in needs `127.0.0.1` loopback inside the app [INFERENCE: spike] | ~1,000–1,500 lines: OAuth + JWKS check + Responses SSE wire + errors + UI | OpenClaw, Devin, Notion, T3 |
| **b1** Run the user's **Claude Code** (`claude -p` stream-json, or claude-agent-acp) | Medium: needs Claude Code installed and signed in (Sahil has it); pile can start `claude auth login --claudeai` | Running it as Claude Code: **allowed**. As the engine under pile's own agent: **tolerated**, ask Anthropic. Billing could move to a separate credit with notice | Stable documented CLI flags; the binary updates itself; Anthropic billing policy has moved twice this year | Consumer terms as a1; transcripts also kept under `~/.claude/projects/` for 30 days (same page) | Claude Code's loop and prompt. Pile's tools over MCP; Claude Code's own tools limited to the pile folder or off. Keeping pile's read-only guarantee means `--tools ""` or Read/Grep/Glob only | **No** (no CLI on iOS) | ~1,000–1,500 lines: process + stream-json, an MCP server for pile's tools, detection, terminal sign-in; or the planned ACP host plus Node ≥ 22 for claude-agent-acp | Zed, obsidian-copilot, claudian, OpenClaw |
| **b2** Run the user's **Codex** (app-server / codex-acp) | Medium: Codex installed and signed in | Tolerated for local/OSS apps; "never permitted for commercial". SIWC is the sanctioned path, and app-server also runs on a SIWC token | Documented app-server protocol | ChatGPT personal data controls | Codex's loop and tools; pile's tools over MCP. It loaded the user's 8 MCP servers in my run (§6) unless `--ignore-user-config` | No | Like b1 | obsidian-copilot, claudian, Zed (ACP) |
| **c** Read the CLIs' stored credentials | Lowest when present | **Forbidden** (Anthropic: "collect, store, or intermediate"; OpenAI: treat as a password) | Bad: a rotating refresh token signs the user out of Claude Code or Codex | As a1/a2 | As a1/a2, needing omp-style impersonation for Claude | No | Low code, high harm | No one I found; omp doesn't |
| **d** API keys (Anthropic, OpenAI) beside OpenRouter | Medium: a console account and billing | Allowed | Stable public APIs | Not training by default. Anthropic deletes in 30 days (<https://privacy.claude.com/en/articles/7996866>); OpenAI logs up to 30 days (<https://platform.openai.com/docs/guides/your-data>); ZDR only by agreement. OpenRouter's ZDR routing is stricter | Pile's own loop. Anthropic would need a Messages wire; OpenAI the Responses or chat wire | Yes | Low to medium | Everyone |
| **e** Local model (Ollama, LM Studio) | Medium to high: install plus a model download | None | Good once installed | Never leaves the Mac | Pile's loop; tool use is weaker on small models (`research/agent-engine.md` §4) | No, short of an on-device model [INFERENCE] | Low: already reachable via `agent.base_url` | Copilot, smart-composer |
| **f1** Point pile at a local proxy (omp auth-gateway, LiteLLM) | High: power users | Inherits the proxy's method (omp: a1) | The proxy's | Pile's "Local (loopback): never leaves this Mac" label would be wrong (§7) | Pile's loop | No | Zero (works today via `agent.base_url`) | Sahil, personally |
| **f2** GitHub Copilot SDK | Medium: Copilot plan plus the Copilot CLI | Allowed (own GitHub OAuth App) | Official SDK, Rust crate | Copilot's terms [not checked] | Copilot's agent; tools via SDK config | Needs the CLI | Medium | OpenCode (partner), Zed |
| **f3** iPhone hands a question to the Mac's Claude Code over sync | Low once b1 is set up | As b1 | Needs the Mac awake; slow (sync cadence) | As b1 | As b1 | Yes, indirectly | High | No one |

## 5. Recommendation

### 5.1 First version

**1. "Continue with ChatGPT" (a3, SIWC), in pile's own agent**

Why SIWC first:
- It is the only subscription route a provider permits in writing for an app like pile.
- It keeps pile's loop, prompt, `SOUL.md`, skills and read-only tools.
- It works on both the Mac and the iPhone.

What to build:
- **Request builder.** A second wire beside chat completions: Responses SSE to `api.openai.com/v1/responses` with `store:false` and `stream:true`.
  - Function tools, `include: ["reasoning.encrypted_content"]` for stateless replay, and none of the fields SIWC rejects.
  - The privacy test pins it: never the OpenRouter block, always `store:false`.
- **Sign-in.** Dynamic registration with `agent_name_hint=pile` and one `ext_agent_host_id` per device.
  - Pile's loopback listener (the Cloudflare one) on `127.0.0.1` with path `/auth/callback`.
  - ID-token validation against JWKS. This adds a JWT/RS256 dependency.
- **Credentials.** Tokens in the keychain. Serialized refresh; revoke on sign-out.
- **Errors.** Each `subscription_sharing_*` code maps to one action, "Manage usage" first.
- **Models.** The picker lists `GET /v1/models` (`visibility: list`).

**2. "Claude Code on this Mac" (b1), Mac only, after Anthropic answers**

What pile does:
- Detects `claude` and `claude auth status --json`.
- Signs in only by opening Terminal on `claude auth login --claudeai`.
- Runs the **user's installed, unmodified binary**. Never reads its keychain item.

How to run it:
- Preferred: `claude -p` with stream-json, `--tools` limited to Read/Grep/Glob or none, `--mcp-config` + `--strict-mcp-config` for pile's own tools, and `--append-system-prompt` (keep Claude Code's prompt, add pile's).
  - It needs no Node, unlike claude-agent-acp, which is 343 MB with its own copy of `claude` and needs Node ≥ 22 (§6). Pile's plan already says it won't bundle Node (`PLAN-v0-agent-platform.md:204-206`).
- When the ACP slot lands, the same thread can move to ACP.

Before shipping to anyone but Sahil:
- Ask Anthropic in writing, through "contact sales" on the legal page: "pile runs the user's own Claude Code, signed in through `claude auth login`, as the agent for the user's own notes; pile never handles tokens; is that within 'hosting Claude Code', and do we need to accept the Commercial Terms?"
- The Agent SDK sentence ("unless previously approved … rate limits for their products") makes this worth a written yes.

**3. Unchanged**
- OpenRouter key and login stay the zero-retention choice.
- Ollama and LM Studio come back as planned.
- Direct Anthropic and OpenAI keys (d) aren't worth a first version: OpenRouter already reaches the same models with stricter retention [INFERENCE: mostly of interest to people with spare console credit].

**4. Never**
- a1 (omp's Claude method).
- c (reading stored credentials).
- Advertising f1.

### 5.2 The setup card

On the first ⌘L, the card offers what fits this device, in this order, one line each, with the privacy promise under each:

| Choice | Line | Privacy line / notes |
|---|---|---|
| **Continue with ChatGPT** | "Use your ChatGPT plan. Counts toward your plan's Codex usage." | "Sent to OpenAI under your ChatGPT account; not zero-retention." After sign-in: OpenAI's one-time "You're using your ChatGPT plan" note, then **Using ChatGPT plan · Manage usage** on the model chip |
| **Claude Code on this Mac** | Shown only when `claude` is found. "Signed in · Max" from `claude auth status`, or **Sign in to Claude Code…**, which opens Terminal on `claude auth login --claudeai` and re-checks when it exits | "Runs your Claude Code; goes to Anthropic under your Claude plan; not zero-retention" (the wording `PLAN-v0-agent-platform.md:213-214` already proposed). If not installed: no row, or a muted "Have Claude Code? Install it to use your Claude plan" link |
| **OpenRouter** | Paste a key, or log in | "Zero-retention providers only" |
| *(later)* **A model on this Mac** | | |

- The chip keeps the per-endpoint promise.
- Errors keep the one-action rule:
  - ChatGPT's limit → Manage usage.
  - Claude Code signed out → Sign in to Claude Code.
  - Claude's 5-hour or weekly limit → "resets at …", taken from Claude Code's `rate_limit_event` (§6).

### 5.3 The iPhone

**ChatGPT**
- Sign in on the phone itself, with its own `ext_agent_host_id` and the same issued client id.
- Tokens go in the iPhone's keychain and never through sync. SIWC wants storage "local and under the user's control", and transferred sessions lose per-host revocation (<https://developers.openai.com/siwc/token-sharing-open-source/self-hosted-vms>).
- The redirect must be `http://127.0.0.1:<port>/auth/callback`. That needs an in-app listener while an `ASWebAuthenticationSession` or Safari view is up [INFERENCE: untested, spike it first].
- If the spike fails, the documented fallback is to complete OAuth on the Mac and move that registration's credential file to the phone over a direct secure channel. After that, the phone owns its refreshes and the Mac signs in separately.

**Claude**
- Claude Code doesn't exist on iOS, so the iPhone offers ChatGPT and OpenRouter.
- A Claude Code thread started on the Mac syncs and can be read on the phone; continuing it there means picking another model.
- f3 (the phone queues a question for the Mac's Claude Code) is possible later but slow.

### 5.4 Questions for Sahil

1. **Is pile open source, and is the agent free to use?**
   - SIWC self-serve covers "open-source and locally hosted apps".
   - A paid app goes through the interest form, and users must never pay pile to use their ChatGPT plan.
   - `Cargo.toml:11` says Apache-2.0, but there is no LICENSE file.
2. **May I write to Anthropic** (legal page → contact sales) about pile running the user's Claude Code? **Are you willing to accept their Commercial Terms** if that is the condition?
3. **Privacy promise.** Both subscription routes are not zero-retention.
   - Claude consumer: 30 days, or 5 years with training on.
   - ChatGPT personal: the training toggle covers Codex tasks; SIWC is unstated.
   - Show them with honest labels and keep OpenRouter as the default? Or keep subscriptions out of Ask?
4. **In a Claude Code thread, how much must stay pile?**
   - Keep Claude Code's prompt and add pile's (safer with Anthropic), or replace it?
   - Its file tools limited to the pile folder, or only pile's tools?
   - The read-only test must still pass.
5. **The Claude Code engine.** Direct `claude -p` (no Node, Claude-only) now, or wait for the ACP host (general, needs Node ≥ 22 for Claude)?
6. **Order.** SIWC first (it reaches the iPhone and is clearly allowed) and Claude Code second? Or Claude Code first because that's what people ask for?

## 6. Measurements on this Mac (2026-10-26)

Throwaway Bun probes, since deleted, ran the CLIs: a raw ACP client (`initialize`, `session/new`, `session/prompt`) and a
raw app-server client. Each model call was one "Reply with the single word: ok" turn on Sahil's own logins, from an
empty folder. Claude Code and Codex kept their own session files from those runs.

| What | Result |
|---|---|
| Installed | `claude` 2.1.308 at `~/.local/bin/claude`: a native Mach-O, 262 MB. `codex` is not on PATH (but `~/.codex/auth.json` exists). Node 24.20 via nvm (`~/.nvm/...`). A GUI-launched pile won't see nvm's PATH [INFERENCE]; obsidian-agent-client resolves PATH through a login shell (`~/ref/obsidian-agent-client/src/acp/acp-client.ts:183-196,256-262`) |
| Credentials present (existence only) | Keychain item `Claude Code-credentials`; `~/.claude/.credentials.json`; `~/.codex/auth.json` |
| `claude --version` / `claude auth status --json` | 0.02 s / 0.64 s. Status gives `loggedIn: true`, `authMethod: claude.ai`, `apiProvider: firstParty` and the plan |
| `claude -p --output-format stream-json --tools "" --max-turns 1` | `system/init` at 2.78 s (`apiKeySource: "none"`, meaning the subscription login), first text 4.35 s, exit 5.53 s. API time 1.54 s. Context 2 + 649 cached + 1,959 cache-written tokens. The stream includes a `rate_limit_event` |
| claude-agent-acp 0.97.0 (SDK 0.3.310) | `npm i` 14.5 s, `node_modules` 343 MB (273 MB of it the bundled `claude` 2.1.310) |
| ↳ `initialize` | 186 ms. Auth methods: `claude-ai-login` and `console-login` (both `terminal`). An `_auth/status_update` gave the account's plan without pile touching credentials |
| ↳ `session/new` with `disableBuiltInTools` and `settingSources: []` | Done at 719 ms. Prompt to first text 2.13 s. 2,588 tokens on the main model plus a hidden side call to a Haiku model of 1,195 tokens |
| ↳ default session (Claude Code's tools + the user's settings) | Prompt to first text 1.54 s; **20,586 tokens** for the same "ok" (11,805 cached + 8,775 written) |
| `@openai/codex` 0.164.0 | `npm i` 7.8 s, 363 MB |
| ↳ `codex app-server`: `initialize` | 0.33–1.09 s. `clientInfo.name` became the user-agent prefix (`pile_probe/0.164.0`) |
| ↳ `account/read` | The existing ChatGPT login was reused from `~/.codex`, type `chatgpt`, a workspace plan |
| ↳ one turn | Default model `gpt-6.1-sol`; first delta 8.05 s, done 9.35 s. **8 MCP servers from the user's own Codex config started** |

Not measured:
- Any omp request (I made none through omp).
- SIWC, which needs pile registered as a client.
- Anything on the iPhone.

## 7. Side finding: the loopback promise

Pile labels any loopback endpoint "Never leaves this Mac" (`PLAN-v0-ask.md:122`, `crates/pile-agent/src/endpoint.rs:7`).
A loopback proxy breaks that: omp's auth-gateway on `127.0.0.1:4000` (§1.6), LiteLLM, or Ollama's cloud models all
forward to the cloud. Before local endpoints return to the setup card, the label could:
- say "On this Mac's network port; where it goes depends on that program", or
- name a known local server (Ollama or LM Studio, by probing `/api/version` or `/v1/models`) before promising more.

That's for Sahil to decide; it is outside this question.
