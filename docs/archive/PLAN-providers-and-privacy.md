# pile providers + privacy: M2, OpenRouter with ZDR, or any OpenAI-compatible endpoint

Status: **Plan, rev 2 (2026-10-08).** Part of `PLAN-roadmap.md`. Rev 2: any OpenAI-compatible endpoint (Ollama,
LM Studio, vLLM, llama.cpp, a company gateway) is a first-class M2 option, not "later". OpenRouter facts from
`docs/research/old-pile-and-openrouter.md` §2 (field names re-checked against
https://openrouter.ai/docs/guides/routing/provider-selection.md lines 51–54, 1258–1271); Ollama / LM Studio facts
from `docs/research/agent-engine.md` §4.

## The promise, per endpoint

pile speaks one wire protocol, OpenAI `chat/completions` with SSE and tools, to an **endpoint** the user picks.
The privacy promise is stated per endpoint kind, shown on the model chip and in the privacy pane:

| Kind | Promise | Badge |
|---|---|---|
| **OpenRouter** | Every request is pinned to zero-data-retention endpoints that don't collect data (§2) | `ZDR` |
| **Local** (base URL resolves to loopback) | Requests never leave this machine | `local` |
| **Custom remote** (any other host) | Requests go to *host* under that host's terms; pile adds nothing and promises nothing | `host name`, amber |

For all kinds: pile has no server, sends no telemetry, and the update check is opt-in with no identifiers.

## 1. Endpoint profiles

```jsonc
// settings.json
"endpoints": [
  { "id": "openrouter", "kind": "openrouter" },                       // base URL fixed: https://openrouter.ai/api/v1
  { "id": "ollama", "kind": "custom", "base_url": "http://localhost:11434/v1", "auth": "none" },
  { "id": "work", "kind": "custom", "base_url": "https://llm.example.com/v1", "auth": "keychain",
    "headers": { "X-Team": "notes" } }
],
"models": { "main": "openrouter:anthropic/claude-sonnet-4.5", "utility": "ollama:qwen3:8b" }
```

- **Presets** in the "Add endpoint" form: OpenRouter, Ollama (`http://localhost:11434/v1`), LM Studio
  (`http://localhost:1234/v1`), llama.cpp server, vLLM, Custom. The user can edit any field; the preset only fills it.
- `base_url` must be `https://` unless the host resolves to loopback (fx applies the same rule,
  `fx-paperoll-acp.md` §A). The kind badge is computed from the resolved host, not from the preset name.
- Keys live in the OS keychain (GPUI `write_credentials`), referenced by endpoint id. Never in `settings.json`.
- Extra headers are allowed for custom endpoints (gateways need them). Extra body fields are **not** user-editable
  in v0: the body is pile's contract (§2).
- Models are addressed as `<endpoint>:<model id>`. "main" and "utility" (titles, compaction) can be on different
  endpoints, e.g. a local utility model and an OpenRouter main model.

## 2. Request invariant

One function builds every request: `fn chat_request(&Endpoint, model, messages, tools) -> Request`. No other path
reaches the network for inference; titles and compaction use it too.

OpenRouter body:

```json
{
  "model": "<id from the ZDR catalog>",
  "messages": [...], "tools": [...], "stream": true,
  "stream_options": { "include_usage": true },
  "provider": { "zdr": true, "data_collection": "deny", "require_parameters": true }
}
```

- `zdr: true` restricts routing to ZDR endpoints and can only tighten account settings (provider-selection.md:1271).
- `data_collection: "deny"`: belt and braces; ZDR is the stronger guarantee.
- `require_parameters: true`: otherwise a provider without tool support can be chosen and silently ignore `tools`
  (provider-selection.md:1108–1112).
- Never sent: `plugins`, `:online` suffixes, server tools. "Tool backends are not filtered by `zdr`"
  (provider-selection.md:1266).
- Headers: `Authorization`, `HTTP-Referer: https://pile.quest`, `X-OpenRouter-Title: pile`. No user, device or
  thread identifiers.

Custom/local body: the same minus `provider`. Unknown fields may be rejected by some servers, and `provider` means
nothing outside OpenRouter. `tool_choice` is omitted (Ollama doesn't support it).

**The test that pins it** (`pile-agent/tests/privacy.rs`, permanent): drive full turns (tool calls, title,
compaction) against a recording fake HTTP client for each endpoint kind. Assert: every OpenRouter request goes to
`https://openrouter.ai/api/v1/` with exactly that `provider` object and no `plugins`/`:online`; no custom/local
request contains `provider`; no request carries identifiers; non-loopback `http://` endpoints are refused at
profile creation.

## 3. Model catalogs

**OpenRouter**: `GET https://openrouter.ai/api/v1/endpoints/zdr` (unauthenticated). Group rows by `model_id`; keep
a model if an endpoint has `tools` in `supported_parameters` and is healthy. Intersect with
`GET /api/v1/models/user` after login so the picker never offers what the account blocks. Cache daily in
`~/Pile/.pile/cache/`, with a baked fallback list for first run.

**Custom/local**: `GET {base_url}/models`. Capabilities aren't reported reliably, so pile probes on first use of a
model: one tiny request with a no-op tool. Results cached per (endpoint, model):
- tool call came back structured → `tools: native`;
- answer came back as text (LM Studio's "default" mode puts unparsed tool calls in `content`) → `tools: none`;
  the model can still chat, but tool-using features are disabled with a visible reason.

**Context length**: OpenRouter reports it. Ollama's OpenAI API can't set it and its default is small, so long
threads truncate silently. pile asks Ollama's native `/api/show` for the effective `num_ctx` when the host is
Ollama, shows it on the context meter, and links to the Modelfile `PARAMETER num_ctx` fix.

## 4. Streaming differences the client must absorb

- Tool-call deltas are accumulated **by `index`**, not `id`. LM Studio streams a name first and then argument
  fragments with empty ids; Ollama sends whole tool calls per chunk; some gateways repeat the id on every chunk.
- `reasoning` / `reasoning_content` deltas are kept and replayed with tool turns where the provider requires it.
- OpenRouter sends `: OPENROUTER PROCESSING` keep-alive comments; usage arrives in the last chunk before `[DONE]`.
- Mid-stream errors arrive as `data:` events with `error`.

## 5. Errors the user sees

| Condition | UI |
|---|---|
| No ZDR endpoint for the model now (OpenRouter error before stream; exact body pinned as a fixture in M2) | "No zero-retention provider is serving *model* right now." Picker. Never retried without `zdr` |
| 401 | "Reconnect *endpoint*" |
| 402 (OpenRouter credits) | Link to credits page |
| 429 | Visible backoff, same request |
| Local endpoint unreachable | "Ollama isn't running at localhost:11434" + retry |
| Model lacks native tools | Chat works; tool features disabled with reason |
| Mid-stream error | Keep partial text, "Retry turn" |

## 6. Onboarding

Triggered by the first agent-shaped action, not at launch; the pad works without any endpoint.

Screen: **Connect a model** with two choices.
1. **OpenRouter** (recommended for quality): OAuth PKCE S256. Random verifier, `state`, listener on
   `127.0.0.1:0`, open `https://openrouter.ai/auth?callback_url=http://localhost:<port>/callback&code_challenge=…&code_challenge_method=S256&state=…`,
   check `state`, `POST /api/v1/auth/keys {code, code_verifier, code_challenge_method}` → `{key}`, close listener,
   10-minute timeout. Fallbacks: paste a key (validated against `/api/v1/models/user`); headless code paste.
2. **Local or custom endpoint**: if something answers on `localhost:11434` or `:1234`, offer it pre-filled with its
   model list. Otherwise the form from §1.

Then pick main and utility models, and see the promise for the chosen endpoint kind. For OpenRouter, recommend the
account-wide ZDR toggles at `https://openrouter.ai/settings/privacy`.

## 7. What leaves the machine

The context builder (`PLAN-agent-and-threads.md` §3) decides content; these guard rails apply to every endpoint
kind, including local (a local model can still be a custom remote tomorrow).
- **Explicit context only**: thread messages, attached files/selections, tool results the agent asked for, enabled
  skill descriptions, `AGENTS.md`. Nothing implicit from other files or threads.
- **Secret redaction** on tool results and attachments: known token formats (OpenRouter, OpenAI, Anthropic, AWS,
  GitHub, Slack, PEM blocks), high-entropy `KEY=value` lines → `[REDACTED:<kind>]`, counted on the tool card.
  Best-effort, documented as such.
- **Deny list** that beats permissions: `.env*`, `*.pem`, `*.key`, `id_*`, `~/.ssh`, `~/.aws`, `~/.gnupg`, keychains,
  browser profiles.
- **"Show request"** on every turn: the exact body sent (key elided), stored in the thread log.

## 8. Usage and cost

Record tokens (and cost, where OpenRouter reports it) per turn from the final usage chunk. Context meter in the
composer; per-thread and per-day totals. Local endpoints show tokens only.

## Open questions

1. Exact OpenRouter error body when no ZDR endpoint exists: verify live and pin.
2. Cancel doesn't stop billing on some providers (Bedrock, Google among them). Show "may still be billed"?
3. Branded OAuth needs a public callback (`https://pile.quest/oauth`) handing the code to the local app. Worth it?
4. Should custom remote endpoints be allowed to carry user-defined extra body fields (some gateways need them), with
   the field list shown in the privacy pane? Deferred until someone needs it.
