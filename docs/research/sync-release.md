# Sync on Cloudflare, the pile you already have, and releases: research for discussion

Research snapshot, 2026-10-25, for discussion with Sahil. Nothing is decided and no product code changed. Every
claim carries a `file:line` in this repo or a URL checked today; `[INFERENCE]` marks what I reasoned but didn't verify.
Numbers marked *measured* come from a throwaway probe (`/tmp/pile-sync-probe`, outside the repo): pile-sync's real
`Sync::run` over a folder carrier with an op-counting `Store`, on a synthetic pile with the journal's exact page sizes
(sizes only, no content), release build, this M4 Mac. Sahil's notes were only read for sizes, mtimes, file counts, and
`git status`; nothing in `~/Projects/journal` was opened or changed.

> "It's time to think about Cloudflare OAuth as well, they are dependable and we will prioritize the syncing frequency
> and mechanism that way. It also needs to be seen how the existing content ends up being handled. Let's discuss the
> release mechanism for both the desktop and iPhone app too." (2026-10-25)

## 0. The short version

- **Cloudflare OAuth exists now for apps like pile.** Since 2026-06-03 anyone can create an OAuth client in their
  account: Authorization Code with PKCE for desktop and mobile apps, scopes named after API-token permissions, private
  clients usable only by your own account without any verification. So pile can do what the roadmap planned
  (`PLAN-roadmap.md:161-165`): sign in once on the Mac, create the bucket, lock its history against deletion, and mint
  **one bucket-scoped token per device**. R2's S3 API doesn't take OAuth tokens, so the token-per-device step stays.
- **R2's free tier is not the limit; the manifest is.** At any cadence worth having, Sahil's two devices use 11–37 %
  of the free million writes a month (*measured* ops × his day). What costs is that every sync uploads or downloads
  the whole manifest (178 KB for a pile like his): one hour of typing synced every 30 s moves **44 MB up and 45 MB
  down**, almost all manifests. A few small fixes in pile-sync come before pushing more often (§3.7).
- **Recommended mechanism**: push about 2 s after typing pauses (at most every 10 s while typing goes on), and when
  pile goes to the back or quits; pull when pile comes to the front and every 30 s while it's there. A Durable Object
  "poke" for seconds-fast Mac↔phone is a later, optional step.
- **The pile you already have has one copy.** `~/Projects/journal` is a git repo with no commits, no remote, `.pile`
  ignored; Time Machine has no destination; pile's backup folder isn't set; it's not in iCloud. Back it up before
  the first sync, and dry-run the first sync on a copy.
- **Releases**: Mac: keep "every commit on this Mac"; for any other Mac, Developer ID + hardened runtime +
  notarization + Sparkle 2 with an appcast on `pile.quest` (R2). iPhone: TestFlight internal testing (no review, 90-day
  builds) from `scripts/release.sh` on this Mac, as decided (`PLAN-roadmap.md:152-155`). Not the Mac App Store.
- **Before the first build leaves this Mac**: a sync format version, because today an older build reads a newer
  record as damage and can cut it off its own log (§5.8).

## 1. Where things stand (from the repo)

| What | State | Where |
|---|---|---|
| Engine, log v2, taking in, carrier, encryption | Built (Sync 0–3, 5) | `PLAN-sync.md:3-6` |
| Connection | Built 2026-10-25 (`PLAN-sync.md`, "The connect screen"): **Sign in with Cloudflare** first (PKCE, loopback, makes the bucket, locks `c/` `o/`, mints this device's bucket token, revokes the OAuth token), then another device's link, then any S3-compatible bucket (endpoint presets, region, Test connection naming the failed capability); checked by a sealed test write; kept in the Keychain (`quest.pile.sync`, per writer). Waits on pile's OAuth client: §2.5 | `crates/pile-sync/src/cloudflare.rs`, `connection.rs`; `crates/pile/src/settings_page.rs` |
| The link | Endpoint, bucket, **the bucket token and the master key** in one hex string: a password | `connection.rs:109-113`; `PLAN-sync.md:461-466` |
| When it syncs | Coming to the front, every 30 s in front, once going to the back; never in the back; one at a time | `crates/pile/src/sync.rs:1-6, 30, 186-196` |
| One sync | Push (LIST own manifests, walk every document's log folder, PUT new chunks and snapshots, PUT a whole new manifest, DELETE the eleventh-oldest), then pull (LIST all manifests, GET every other device's newest, GET missing chunks) | `crates/pile-sync/src/lib.rs:188-193, 238, 271-300, 655-663, 695-722` |
| Write-once | `If-None-Match: *` on every PUT; a client courtesy, not enforced by the bucket | `crates/pile-sync/src/store.rs:150-171` |
| Not yet | A token per added device minted from the Mac; recovery phrase; images and other files; deletes; thread places; uploads one at a time | `PLAN-sync.md`, "Not yet" under the connect screen |
| Deferred to the Cloudflare connection | Per-device signing keys; one-time expiring invites with scoped, non-delete tokens | `PLAN-sync.md:461-466` |

## 2. Connecting Cloudflare

### 2.1 What Cloudflare offers (checked 2026-10-25)

| Fact | Source |
|---|---|
| Self-managed OAuth clients for every account since 2026-06-03 (before: a few hand-onboarded partners, and Wrangler) | [changelog](https://developers.cloudflare.com/changelog/post/2026-06-03-public-oauth-clients/), [blog, 2026-06-24](https://blog.cloudflare.com/oauth-for-all) |
| Only the Authorization Code flow; desktop, mobile and CLI apps use PKCE (`S256`) with no client secret. No device flow, no client credentials | [Create your OAuth client](https://developers.cloudflare.com/fundamentals/oauth/create-an-oauth-client/) |
| New clients are **private**: only members of the owning account can authorize them, and no domain check is needed. Public needs a name, logo, client URL and a DNS TXT proof of the URL's domain, and **can't be undone** | same page |
| Scopes are API-token permission names; scopes can be marked optional; `GET /oauth/scopes` lists them (needs a token) | same page |
| Endpoints: `https://dash.cloudflare.com/oauth2/auth`, `/oauth2/token`, `/oauth2/revoke`; users revoke apps in the dashboard | [Integrate](https://developers.cloudflare.com/fundamentals/oauth/integrate-with-cloudflare/), blog |
| Reusing a refresh token invalidated the whole token chain on their Hydra 1.x; 2.x has a grace period | blog |
| Redirects are fixed per client and matched exactly: the `cf` CLI's client uses `http://localhost:8877/oauth/callback`; Wrangler's "will always redirect to a callback server at `localhost:8976`". The `cf` client registers `workers-r2.write`, `workers-r2-bucket-item.write` and `account_api_tokens:create` among its scopes | [`workers-auth/src/cf/constants.ts`](https://github.com/cloudflare/workers-sdk/blob/main/packages/workers-auth/src/cf/constants.ts), [`cf/scopes.ts`](https://github.com/cloudflare/workers-sdk/blob/main/packages/workers-auth/src/cf/scopes.ts), [Wrangler commands](https://developers.cloudflare.com/workers/wrangler/commands/general/) |
| R2's S3 API takes S3 credentials, not OAuth tokens. From an API token: access key id = the token's id, secret = SHA-256 of its value. Bucket-scoped permission groups: *Workers R2 Storage Bucket Item Write/Read*; "You must purchase R2 before you can generate an API token" | [R2 authentication](https://developers.cloudflare.com/r2/api/tokens/) |
| Creating a bucket needs *Workers R2 Storage Write*; minting an account token needs *Account API Tokens Write* | [buckets.create](https://developers.cloudflare.com/api/resources/r2/subresources/buckets/methods/create/), [accounts.tokens.create](https://developers.cloudflare.com/api/resources/accounts/subresources/tokens/methods/create/) |
| Temporary credentials: from a parent R2 token, one bucket, a preset (`object-read-write`, …), optional prefixes/objects, at most 7 days; or signed locally as a JWT, which alone can list exact S3 actions (e.g. no `DeleteObject`). Revoking the parent kills them all | [Temporary credentials](https://developers.cloudflare.com/r2/api/s3/temporary-credentials/), [API](https://developers.cloudflare.com/api/resources/r2/subresources/temporary_credentials/methods/create/) |
| Bucket locks: per-prefix rules that block delete **and overwrite** for a period or indefinitely | [Bucket locks](https://developers.cloudflare.com/r2/buckets/bucket-locks/) |
| R2 free tier: 10 GB-month, 1 M Class A (PUT, LIST…), 10 M Class B (GET, HEAD) a month; DELETE free; egress free. Beyond: $4.50 / M A, $0.36 / M B, $0.015 / GB-month | [R2 pricing](https://developers.cloudflare.com/r2/pricing/) |
| Location hints at bucket creation (best effort, first creation only) | [Data location](https://developers.cloudflare.com/r2/reference/data-location/) |
| Dependability: R2 had two global incidents in 2025 (all operations failing 59 min on 2025-02-06; all writes failing 67 min on 2025-03-21) | [2025-02-06](https://blog.cloudflare.com/cloudflare-incident-on-february-6-2025/), [2025-03-21](https://blog.cloudflare.com/cloudflare-incident-march-21-2025/) |

What this means for pile: an outage only delays sync, because every device writes locally and the bucket is a
carrier (`PLAN-sync.md:15-16`); "dependable" matters most for **not losing what reached the bucket** (§2.2, locks) and
for the token flow working when you add a device.

Unverified: whether a *self-managed* client may request the API-token scope (the `cf` client has it; confirm with
`GET /oauth/scopes` once the client exists). If it can't, Settings says so and points to the S3 section, where an R2
token made in the dashboard works as before (§2.5, step 4).

### 2.2 First sign-in, as pile would do it

On the Mac, Settings → **Connect Cloudflare…**:

1. Open Cloudflare's consent page with PKCE: `ASWebAuthenticationSession` (no local server; `https` callbacks on
   macOS 14.4+) or a loopback redirect as Wrangler does. Client: private, in Sahil's account. Scopes: R2 Storage Write
   (buckets, locks), Account API Tokens Write, and reading the account list (`account:read` in the `cf` client's
   catalog). **No `offline_access`**: pile keeps no OAuth token after this.
2. Pick the account (`GET /accounts`). If R2 isn't enabled, open the dashboard's R2 page: enabling it (a card) is the
   one manual step (`PLAN-roadmap.md:165`).
3. `POST /accounts/{id}/r2/buckets` with a random name (`pile-k3f9…`) and a location hint near Sahil (APAC)
   `[INFERENCE: closer region, lower latency; R2 calls hints best effort]`.
4. `PUT …/r2/buckets/{bucket}/lock`: `c/` (chunks) and `o/` (snapshots) locked **indefinitely**; `m/` (manifests,
   pruned to ten per device, `lib.rs:122-123, 655-663`) unlocked.
5. `POST /accounts/{id}/tokens`: *Workers R2 Storage Bucket Item Write* on that bucket only, named
   `pile · MacBook Pro · 2026-10-25`. Keep `id` and `sha256(value)` as the S3 key in the Keychain, as today.
6. Generate the master key locally (`connection.rs:55`), check with the sealed probe (`connection.rs:144-179`), sync.

**Adding the iPhone**: the Mac repeats steps 1 and 5 for a token named `pile · iPhone`, and hands the phone a link with
*that* token and the key (Universal Clipboard as today, or a QR code; `gpui-mobile` already links the camera,
`crates/pile-ios/ios/project.yml:48-52`). The phone never talks to Cloudflare's API.

**Removing a device**: Settings on any other device → consent → `DELETE /accounts/{id}/tokens/{token}`; its next request
fails. It still holds the key and its own copy. If it was lost or stolen, rotate: a new key and bucket, everything sent
again, which per-connection sync state already supports (`PLAN-sync.md:451-453`); measured cost in §4.3.

Why the lock matters: today the token in a link can delete or overwrite every object, because write-once is only the
client's `If-None-Match` (`store.rs:150-171`). Sealing catches overwrites (G8), but a deleted chunk that no device kept
is gone. With `c/` and `o/` locked, a leaked token can at worst delete manifests, which the devices republish
(`lib.rs:705-711` reports it). The deliberate clean-up step (`PLAN-sync.md:188`) then needs the lock lifted with an OAuth
consent, which is what "deliberate" should mean.

### 2.3 The options, judged

Every option keeps end-to-end encryption: the bucket sees sealed bytes under keyed names (`crypto.rs:1-7`), sizes,
times and IP addresses.

| # | Option | Dependability | Privacy | Setup and iPhone | Cost to build and keep | Verdict |
|---|---|---|---|---|---|---|
| 1 | **OAuth on the Mac; pile makes the bucket, the lock and a token per device** (§2.2) | Only Cloudflare in the path; the OAuth flow is needed only to add or remove a device | Nothing but Cloudflare; no OAuth token kept | One browser hop on the Mac; the phone gets a link | A PKCE client, ~5 REST calls, no server | **Recommended** |
| 2 | OAuth on every device (each mints its own token) | Same | Same; the link then carries only the key | Cloudflare login on the phone (password, 2FA) via `ASWebAuthenticationSession`; an `https` callback needs iOS 17.4+ and Associated Domains on `pile.quest` | Option 1 plus the iPhone flow and `pile.quest`'s AASA file | Later, if devices should consent for themselves |
| 3 | Paste an API token / R2 S3 keys (today) | Same | Same | Manual: make bucket, token, copy secret; tokens tend to be broad; per-device tokens by hand | Built | **Keep as the fallback** (no OAuth, other S3 providers) |
| 4 | A parent token, devices get temporary credentials (≤ 7 days, prefix-scoped, no delete) | Sync stops if renewal can't run within a week | Same | Renewal needs the parent's secret on a device or a server; prefix scoping needs chunk names under the writer (`c/<writer>/…`, today `c/<hash>`, `lib.rs:417-419`): a format change | Medium | Only with row 6; the lock gives most of the safety for less |
| 5 | Cloudflare Access | Access guards HTTP apps, not R2's S3 endpoint; it needs a Worker in front of R2 anyway | Adds an identity provider | Access login on the phone | High | **No** on its own |
| 6 | A small Worker **in Sahil's account** (deployed at connect time) holding the parent secret, handing devices short scoped credentials after a device-key signature; also hosts the poke (§3.4) | A Worker joins the path; sync degrades to "stale credentials" if it breaks | Still only Cloudflare | Same as 1 | A second codebase (JS or workers-rs) with its own upgrades | **Later**: the natural home for `PLAN-sync.md:461-466`'s per-device signing keys and expiring invites |
| 7 | A pile-run broker Worker on `pile.quest` for everyone | Sahil runs a service | pile would hold users' credentials: an account, which the roadmap rules out (`PLAN-roadmap.md:57`) | Easiest for strangers | Ongoing ops | **No** |
| 8 | Other carriers: an iCloud Drive or Syncthing folder (`file://`, works today); AWS S3 (honours `If-None-Match` since [2024-08-20](https://aws.amazon.com/about-aws/whats-new/2024/08/amazon-s3-conditional-writes/)); CloudKit | iCloud's timing is opaque (no "uploaded" signal) `[INFERENCE]`; S3 is as dependable, with paid egress | Equal (pile seals everything) | iCloud needs an iCloud container entitlement on iOS; Apple-only, so no web guest later (`PLAN-sync.md:246-250`) | Folder: built; S3: built; CloudKit: a new `Store` | Folder stays for tests and as an escape hatch; R2 stays the carrier |

### 2.4 iPhone sign-in, if it's ever needed

`ASWebAuthenticationSession` shows the system sheet naming the domain and can reuse Safari's Cloudflare session. An
`https` callback (`.https(host:path:)`) needs iOS 17.4+ ([Apple](https://developer.apple.com/documentation/authenticationservices/aswebauthenticationsession/callback/https(host:path:)))
and Associated Domains whose AASA file also declares `webcredentials`
([Auth0 note](https://support.auth0.com/center/s/article/auth0-https-scheme-does-not-work-for-ios-universal-link));
the project targets iOS 17.0 (`project.yml:7`). A custom-scheme callback works on 17.0, if Cloudflare accepts
non-`https` redirect URIs (unverified). With option 1, none of this is needed now.

### 2.5 Making pile's OAuth client (for Sahil, once)

pile reads the client id from `PILE_CLOUDFLARE_CLIENT_ID`: in the environment when it runs, or baked in when it's
built (`option_env!`, `crates/pile-sync/src/cloudflare.rs`, `Cloudflare::configured`). Until it's set, the button
says this build has no Cloudflare sign-in and points to the S3 section.

1. Cloudflare dashboard → your account → **Manage Account → OAuth clients → Create client**
   ([direct](https://dash.cloudflare.com/?to=/:account/oauth-clients)). You need Super Administrator,
   Administrator or OAuth Client Write on the account.
2. Client name `pile`. Response type **code**. Grant type **authorization_code**. Token authentication method
   **none** (a public client: PKCE `S256`, no secret; pile never holds one).
3. Redirect URL, exactly: **`http://127.0.0.1:47321/pile/oauth/callback`**. pile listens on that port and path only
   (`cloudflare::REDIRECT`, `PORT`, `CALLBACK`), takes one `GET` on the path (anything else gets 404), then closes.
   Cloudflare matches a client's redirect exactly, port included: its own Wrangler client "will always redirect
   to a callback server at `localhost:8976`" ([Wrangler docs](https://developers.cloudflare.com/workers/wrangler/commands/general/)),
   so pile never falls back to another port; if 47321 is taken, sign-in says so, naming it. 47321 is unassigned at
   IANA (the 47101–47556 block, checked 2026-10-25), isn't Wrangler's 8976, and is below macOS's ephemeral range
   (49152–65535, `sysctl net.inet.ip.portrange`), so no outgoing connection is handed it. Should something on the Mac
   hold it for good: register `http://127.0.0.1:<other>/pile/oauth/callback` instead and set
   `PILE_CLOUDFLARE_PORT=<other>` beside the client id. `127.0.0.1`, not `localhost` (which can resolve to `::1`
   where nothing listens).
4. Scopes, all **required**: `account:read` (pick the account), `workers-r2.write` (make the bucket, set its lock),
   `account_api_tokens:create` (the bucket's token). No `offline_access`: pile keeps nothing after the sign-in. If
   `account_api_tokens:create` isn't offered to a self-managed client, create the client without it and tell me:
   the sign-in then fails with "without letting pile make the bucket's key" and the S3 section is the way in.
5. Leave it **private** (only your account can use it; no domain check). Create it and copy the **Client ID**.
   The same, by API (a token with *OAuth Clients Write*):
   ```bash
   curl -X POST "https://api.cloudflare.com/client/v4/accounts/$ACCOUNT_ID/oauth_clients" \
     -H "Authorization: Bearer $API_TOKEN" -H "Content-Type: application/json" \
     -d '{"client_name":"pile","grant_types":["authorization_code"],"response_types":["code"],
          "token_endpoint_auth_method":"none","redirect_uris":["http://127.0.0.1:47321/pile/oauth/callback"],
          "scopes":["account:read","workers-r2.write","account_api_tokens:create"]}'
   ```
6. R2 must be on in the account (R2 → Overview, once; the free tier needs a card). pile says so if it isn't.
7. `export PILE_CLOUDFLARE_CLIENT_ID=<the id>` where the build runs (the git hook's `scripts/install-latest.sh`
   inherits your shell's environment `[INFERENCE]`), rebuild, then Settings → **Sign in with Cloudflare**. Cargo
   rebuilds when the variable changes. The iPhone doesn't need it: it joins with the Mac's link.

**Why a loopback redirect.** RFC 8252 §7.3 (OAuth for native apps) names the loopback redirect for desktop apps:
the system browser shows Cloudflare's own page (pile never sees the password), and the browser hands the code to
`127.0.0.1`, which never leaves the Mac. The client is private: only members of Sahil's account can authorize it.
A code another local process catches (one that grabbed the port first, or reads the request) is useless without
the PKCE verifier, which stays in pile's memory, and the `state` check refuses a callback from any sign-in pile
didn't start. Alternatives, judged:
- **A claimed `https` redirect on `pile.quest`** through `ASWebAuthenticationSession` (`https` callbacks need macOS
  14.4+ / iOS 17.4+ and Associated Domains whose AASA file is served from `pile.quest`): only pile can receive it,
  and it would give the iPhone a sign-in of its own. It needs the domain set up, the entitlement in both apps, an
  Objective-C bridge for the session, and the iPhone's minimum raised from 17.0. **The later step**, when the
  iPhone should sign in itself.
- **A custom scheme (`pile://oauth/callback`)**: any app can claim a scheme, so it proves no more than the
  loopback; PKCE still protects the code. On the Mac no better than loopback, and whether Cloudflare accepts a
  non-`https`, non-loopback redirect is unverified. Not taken.
- **The device flow** (a code typed on a Cloudflare page; Wrangler has it since 2026-08-04): Cloudflare doesn't offer
  it to self-managed clients ("does not support … Device Authorization … for third-party clients",
  [Create your OAuth client](https://developers.cloudflare.com/fundamentals/oauth/create-an-oauth-client/)). Not
  available.

What pile then does, verified against Cloudflare's API reference (2026-10-25) and a stand-in in the tests:
`GET /accounts`; `GET`/`POST /accounts/{id}/r2/buckets` (`{"name":"pile-<8>"}`); `GET
/accounts/{id}/tokens/permission_groups?name=Workers R2 Storage Bucket Item Write`; `POST /accounts/{id}/tokens`
with that group on `com.cloudflare.edge.r2.bucket.{id}_default_{bucket}`; lists the whole bucket with the new key
until it works (up to 30 s; a bucket that was there must be empty); then, last, `GET` and `PUT
/accounts/{id}/r2/buckets/{bucket}/lock` (rules `pile-chunks` `c/` and `pile-objects` `o/`, `Indefinite`, the
bucket's other rules kept, as `PUT` replaces them all; a rule under pile's id that isn't exactly that is
replaced); `POST /oauth2/revoke`. A failure after the bucket or token exists takes them back (`DELETE
…/tokens/{token}`, the lock rules as they were, `DELETE …/r2/buckets/{bucket}` for a bucket pile made). Not yet tried
against the real Cloudflare: it needs the client.

## 3. How often, and how

### 3.1 A day of Sahil's writing (sizes and mtimes only)

`.pile/log` in the journal: 9.07 MB in 194 segment files across 132 document folders, written 2026-10-09 → 10-25.
Bytes per day (segments are named by date): 12 KB, 30 KB, 113 KB, 129 KB, 130 KB, 136 KB, 249 KB, **330 KB
(median)**, 356 KB, 626 KB, 642 KB, 1.21 MB, 1.24 MB, 1.47 MB, 2.39 MB (15 writing days of 17; mean ~600 KB). On a
typical day 2–8 segments grow; on 10-25, 59 (most a few hundred bytes: pages opened under v2). The biggest single day
page segment is 1.5 MB. So a day's writing is a few hundred KB of history: storage is never the issue (~0.2 GB a year).

### 3.2 What a sync costs (*measured*)

Synthetic pile: 636 day pages and 16 notes at the journal's sizes, 17,238 edits of history on 51 pages; the phone
pulls every 30 s while the Mac types one edit a second for an hour.

| What | Class A | Class B | Up / down | Local time |
|---|---|---|---|---|
| Idle sync (nothing new), on the Mac | 2 | 1 (the other's whole manifest) | 0 / 0 (the phone's manifest is tiny); the phone's idle sync downloads the Mac's 178 KB `[from the code, §3.7]` | 20 ms |
| One hour typing, Mac syncs every **30 s** | 969 | 1,132 | 44.8 / 45.2 MB (manifests 44.0 / 44.2) | 104 ms per Mac sync |
| … every **10 s** | 1,929 | 1,612 | 90.5 / 88.0 MB | 68 ms |
| … every **3 s** | 5,289 | 3,292 | 255.9 / 237.4 MB | 52 ms |
| Seven such days at 30 s | 6,783 | 4,048 | manifest 177.9 → 189.0 KB | — |

Roughly 4 Class A per sync. The manifest is ~250 bytes per document plus ~16 per chunk, re-sent whole.

### 3.3 When to push, judged

| Option | Loss window if the device dies (G5's "disk dies" row, `PLAN-guarantees.md:31`) | Other device sees it | Ops | Verdict |
|---|---|---|---|---|
| On quit / going to the back only | The whole session | Only after you leave | Fewest | No: one bad day loses a day |
| Fixed interval (today: 30 s in front) | ≤ 30 s, plus everything typed just before going to the back on iPhone (§3.6) | ≤ 30 s + their pull | Fixed, whether you type or not | Fine, but blunt |
| **On a pause**: ~2 s after typing stops, once the log is flushed (`crates/pile/src/pad.rs:68, 1631-1634` already flushes every 2 s), at most every 10 s while typing continues; plus going to the back, quit, day change; retry with backoff offline | ~2–10 s of typing | seconds after you pause + their pull | ≤ the 10 s row above | **Recommended** |
| Every keystroke batch | ~100 ms | — | ≥ the 3 s row; R2 latency per push is more than a batch | No |

A push-only path (skip the pull's LIST and GETs when only pushing) makes the pause trigger cheaper still.

### 3.4 How the other devices find out, judged

| Option | Latency | Cost | Works on iPhone in the back | Verdict |
|---|---|---|---|---|
| Focus + interval polling (today, 30 s) | ≤ 30 s while in front | 2 A per poll: ~240 an hour in front | No | **Keep**; maybe 60 s when nothing changed for a while |
| **Durable Object "poke"**: devices in front hold a hibernating WebSocket to a DO in Sahil's account; after a push a device sends `{writer-hash, seq}` (no content); others pull at once | ~push time + 0.1 s `[INFERENCE]` | Free plan: 100,000 DO requests/day; incoming WebSocket messages billed 20:1; hibernation avoids duration ([DO pricing](https://developers.cloudflare.com/durable-objects/platform/pricing/)) | No (sockets die in the back) | **Later, optional**: needs a Worker deployed in his account (§2.3 row 6) |
| R2 event notifications → Queue → Worker → DO | Same, more parts | Queues free plan: 10,000 ops/day, ~3 ops a message ([Queues pricing](https://developers.cloudflare.com/queues/platform/pricing/)); one message per manifest even filtered to `m/` runs out on heavy days | No | No: the device that pushed already knows |
| APNs background push from a Worker | Wakes the phone in the back | Apple: "don't try to send more than two or three per hour", delivery not guaranteed, 30 s to run ([Apple](https://developer.apple.com/documentation/usernotifications/pushing-background-updates-to-your-app)) | Sometimes | No for now: needs Sahil's APNs key in a Worker; throttled |
| `BGAppRefreshTask` | When iOS decides; up to 30 s | Free | Sometimes | Optional: today's page fresher when opened |
| Pull when opened (today) | Whatever you wrote elsewhere lands as the page opens (`PLAN-sync.md:343-354`) | — | — | **Keep** |

### 3.5 Per month, for Sahil (two devices)

Assumed day `[INFERENCE]`: Mac in front 8 h of which 2 h typing, phone in front 1 h. Class A from §3.2 (the typing rows
include the phone's pulls, so this is an upper bound).

| Cadence | Class A / day | / month | Share of free tier | Bill |
|---|---|---|---|---|
| Today (30 s) | 2 × 969 + 7 × 240 = 3,618 | ~109,000 | 11 % | $0 |
| **Pause, ≤ every 10 s** | 2 × 1,929 + 1,680 = 5,538 | ~166,000 | 17 % | $0 |
| Pause, ≤ every 3 s | 2 × 5,289 + 1,680 = 12,258 | ~368,000 | 37 % | $0 |
| A 5-hour writing day at ≤ 10 s, every day | 10,605 | ~318,000 | 32 % | $0 |

Class B stays under 1 % of its free tier; storage under 1 GB for years (§3.1), 16.5 MB more if attachments sync. Even
2 M Class A a month over the free tier would cost $4.50. Cost doesn't choose the cadence; traffic and battery do.

### 3.6 What the guarantees (`PLAN-guarantees.md:39-48`) need from this

| Claim | Needs |
|---|---|
| G1–G3 (local durability) | Nothing from sync; the cadence must never wait on the network (it doesn't: sync is off the UI thread, `sync.rs:4`) |
| G4 (convergence) | A sync format version that covers the merge's rules (tie-break and all): two builds that merge the same edits differently break G4 between them (§5.8) |
| G5 (no lost edits across devices) | Push on a pause and on going to the back; **on iPhone, `beginBackgroundTask` around that push** (`crates/pile-ios/ios/main.m:130-133` does none, so iOS may suspend it mid-flight); retry; the quiet "only on this device" sign the guarantees doc asks for (`PLAN-guarantees.md:31`); bucket locks so what reached the bucket can't be deleted with a leaked token |
| G6 (history never destroyed) | Extends to the bucket through the lock; clean-up only after lifting it |
| G7 (other apps' writes) | Sync 4: today an outside edit travels only once pile opens that page (§4.4) |
| G8 (bad bucket data rejected) | Unchanged; skipping an unchanged manifest by its listed number (§3.7) keeps the rollback check, which also compares numbers (`lib.rs:738-746`) |

### 3.7 Found in the code: fix before syncing more often

1. **Every pull downloads every other device's newest manifest, changed or not** (`lib.rs:714-722`; `load_manifest`
   always GETs, `lib.rs:581-595`). The LIST already gives its number and the state remembers the last taken
   (`lib.rs:738-751`): skip the GET when equal. Idle phone traffic goes from 178 KB per 30 s to nothing.
2. **Every push sends the whole manifest** (`lib.rs:286-300`; "all of it, so the latest manifest is all another
   needs", `lib.rs:59-67`). Delta manifests (changes since the last full one, a full one every N) or manifests sharded
   by document cut a push to under 1 KB `[INFERENCE]`. Pairs with compacting closed day segments (`PLAN-sync.md:251`),
   since the chunk list grows with every push (+11 KB a week at 30 s, *measured*).
3. **The phone answers every landing with its own push**: taking in writes a `merge` record, so its segment grows and
   it publishes a 176 KB manifest each time (*measured*; `PLAN-sync.md:388-389` already keeps the Mac from landing it
   back). Publish merge-only growth lazily (with the next real edit, or every few minutes).
4. Push walks every document's log folder (`lib.rs:271-274`): 52–104 ms per sync here, more on the phone. A set of
   documents whose log grew, from the writer thread, makes a pause-push cost what changed.
5. Uploads and downloads go one at a time (`PLAN-sync.md:417`): what makes first syncs take minutes (§4.3).

## 4. The pile Sahil already has

### 4.1 What's there

| | |
|---|---|
| Where | `~/Pile` → `~/Projects/journal`; 34 MB in all |
| Pages | 636 day pages, 689 KB of text (median 372 B, largest 104 KB); 16 other notes (`notes/`, `threads/`, `agent/`) |
| Attachments | `assets/`: 65 files, 16.5 MB (median 144 KB, largest 1.7 MB) |
| `.pile` | 15 MB: `log` 9.1 MB (194 segments, 132 documents), `objects` 0.6 MB (129), `threads` 2.2 MB, `perf.jsonl` 2.0 MB, `index.db` 348 KB; no `sync/` (this pile has never synced) |
| git | `git status`: "No commits yet on main"; six untracked top-level entries; `.pile` ignored (`git check-ignore`); no remote |
| Where it came from | 614 Obsidian days copied once (`PLAN-roadmap.md:82, 205`); the Obsidian vault is in iCloud Drive (`iCloud~md~obsidian/Documents/…`, 1,559 `.md` files, 8 changed since 2026-09-21) |

### 4.2 How it's backed up today: it isn't

`tmutil destinationinfo`: "No destinations configured". `.pile/settings.json` has no `backup.folder`, so pile's
snapshots (`crates/pile/src/backup.rs:1-4`) never run. The folder isn't under iCloud Drive, and git holds nothing.
Everything written in pile since 2026-10-09, and the history of every edit, exists only on this Mac's disk. The first
sync would also be the first copy anywhere else; that's reason to back up before it, not to wait for it.

### 4.3 The first sync

What happens (`lib.rs:195-227`): pile opens every Markdown page once so each has a log v2 base (written into `.pile`;
the `.md` files are opened, not rewritten `[INFERENCE from PLAN-sync.md:383-384; checked in the dry run]`), then pushes.

*Measured* on the synthetic pile: **1,409 Class A (703 chunks, 686 snapshots), 5.0 MB, 27.6 s of local work** (opening
~650 pages; no network). His real history is 9.1 MB against the probe's 3.2 MB, so expect **~11 MB and ~1,500 PUTs**
`[INFERENCE]`. Over the network, one request at a time: Cloudflare's edge is ~20–25 ms away from here (TLS to
`api.cloudflare.com`, measured), R2 requests travel on to the bucket's region; at 50–250 ms a request that's 1.5–6
minutes `[INFERENCE]`, under a minute with eight in flight.

### 4.4 Attachments, threads, other apps, git

- **Attachments** don't sync yet (`PLAN-sync.md:414`). They're already named by content (`PLAN-roadmap.md:75`), which
  fits write-once objects (`a/<keyed hash>`) with the path in the manifest. 16.5 MB today.
- **Threads**: thread notes in `threads/` are pages and sync; `.pile/threads` (raw model traffic, 2.2 MB) and thread
  places don't (`PLAN-sync.md:415`).
- **Files edited by other apps** (Obsidian, vim, the Files app, a `git checkout`): when pile next opens the page, the
  change is folded in as this device's edit (`crates/pile-core/src/log.rs:723-724`; `doc.rs:283`). A page changed
  outside and never opened again doesn't travel: push looks only at log growth (`lib.rs:312-358`). Sync 4's watcher
  closes that (`PLAN-sync.md:158-171`).
- **The git history**: there is none to carry. If git should be a backup, it's another app writing files, and `.pile`
  stays ignored.

### 4.5 The second device's first sync (*measured*)

An empty phone joining: **1,390 GETs, 5.0 MB, 26.0 s local**, 647 pages made from the Mac's history. On its next sync
it publishes a base for each page it made: **1,297 Class A, 648 GETs (snapshots already there, read back), 1.6 MB
up**. Network time on top, by the same reckoning: several minutes on one request at a time `[INFERENCE]`.

If the phone already has pages (its beta pile in `Documents`): today's page started on both from the date's
frontmatter merges into one; day pages from before that go side by side as `<day>.<device>.md`; a plain file both had
with different text ends with both texts in it (`PLAN-sync.md:393-397, 415-416`). A TestFlight build replaces the
`ios.sh` build in place: same bundle id and team, so the phone's pile and Keychain stay `[INFERENCE]`.

### 4.6 A safe path

1. **Two backups first**: pile → Backup Folder… on an external disk (content-addressed, write-once), and Time Machine
   or a `ditto` copy of the whole folder, `.pile` included.
2. **Dry run on a copy** in a test (as `crates/pile-core/tests/real_pile.rs` does for Sync 2): copy the journal, sync
   it through a folder carrier under two made-up writers, join an empty pile, compare every page byte for byte, report
   ops, bytes and time. Not the CLI on a copy: the Keychain item is per writer and the writer is per install
   (`connection.rs:126-137`), so a copy would overwrite the real pile's connection.
3. **Connect** (§2.2) on Wi-Fi; first sync from the Mac; `pile sync status` until clean.
4. **Prove the bucket restores**: join it from an empty pile in `/tmp` under a fresh writer; diff every page.
5. **Phone**: copy its pile out first (Files app or `devicectl … copy from`), then join.
6. Leave the Obsidian vault as it is: it's the original of the imported days.

## 5. Releases

### 5.1 Today

- **Mac**: git hooks build every commit in a worktree and install it into `/Applications` (`scripts/install-latest.sh:2-8`);
  `bundle.sh` signs with the first Developer ID identity, which this keychain has ("Developer ID Application: Sahil
  Shubham (A8D4TQHF42)"), but **without hardened runtime or a secure timestamp** (`scripts/bundle.sh:46-48`), and
  nothing is notarized. Version `0.0.1`; build number = the commit's short hash (`bundle.sh:36-37`), which doesn't
  increase.
- **iPhone**: `scripts/ios.sh device` builds a development build with automatic signing (team `A8D4TQHF42`,
  `project.yml:12`) and installs it on the paired phone (`ios.sh:110-125`); build number fixed at `1` (`project.yml:27`).
- **Decided**: releases from this Mac, no CI runners; `scripts/release.sh` (not written) refuses unless tests, clippy
  and both benchmarks pass, then signs and notarizes the Mac app and uploads the iPhone build to TestFlight
  (`PLAN-roadmap.md:152-155, 264`). The bundle id `quest.pile` becomes permanent with the first upload (`:181-182`).
- The repository has no remote (`git remote -v` is empty).

### 5.2 Mac, judged

| Option | What it takes | For pile | Verdict |
|---|---|---|---|
| Every commit on this Mac (today) | Nothing | Only this Mac | **Keep** as the dev channel |
| **Developer ID + notarization + Sparkle 2** | `codesign --options runtime --timestamp`; `notarytool` and stapling; a monotonic build number; Sparkle's framework in `Contents/Frameworks`, an EdDSA key, `generate_appcast`; appcast and zips on an R2 bucket under `pile.quest`. Channels by `<sparkle:channel>` ([Sparkle publishing](https://sparkle-project.org/documentation/publishing/)); latest 2.10.1, 2026-10-25 | The well-trodden path; an Objective-C framework called from Rust | **Recommended** once there's a second Mac |
| Developer ID + own updater (Zed's way) | Download, verify an Ed25519 signature and the code signature, swap the bundle as `bundle.sh` already does; Zed checks `/releases/{channel}/{version}` and installs with `hdiutil` + `rsync` ([`auto_update.rs`](https://github.com/zed-industries/zed/blob/main/crates/auto_update/src/auto_update.rs)) | No framework; every edge case (permissions, relaunch, translocation) is ours | Credible alternative; precedent in a GPUI app |
| Mac App Store (or TestFlight for Mac) | App Sandbox is required for App Store builds ([Apple](https://developer.apple.com/documentation/xcode/preparing-your-app-for-distribution); guideline 2.4.5(i), [App Review Guidelines](https://developer.apple.com/app-store/review/guidelines/)); review on every update | Breaks the `pile` CLI link, opening any folder without a bookmark, and the agent running tools under its own Seatbelt profile (`PLAN-roadmap.md:268`) | **No** |
| Homebrew cask (own tap) | Notarized: Homebrew disables casks failing Gatekeeper from September 2026 ([Homebrew 5.0.0](https://brew.sh/2025/11/12/homebrew-5.0.0)) | An install/upgrade path for terminal people; `auto_updates true` with Sparkle | Optional, after notarization |

### 5.3 iPhone, judged

| Option | Reach | Review | Lifetime | Verdict |
|---|---|---|---|---|
| Development build via `ios.sh` (today) | Phones registered to the team, by cable or pairing | None | The development profile's `[INFERENCE: about a year]` | **Keep** for development |
| Ad hoc | Up to 100 registered devices a year | None | The profile's | Only for a few named testers |
| **TestFlight, internal** | Up to 100 App Store Connect users; available right after processing | **None** | 90 days a build ([TestFlight](https://developer.apple.com/help/app-store-connect/test-a-beta-version/testflight-overview)) | **Recommended** for Sahil's daily phone (nightly/beta) |
| TestFlight, external | Up to 10,000 by email or link | Beta App Review for a version's first build | 90 days | For others, later |
| App Store | Everyone | Every update | — | Later |

What the first upload needs, beyond `release.sh`: an Apple Distribution certificate (automatic signing can make it);
an App Store Connect API key (for `notarytool` too); a privacy manifest declaring required-reason APIs (file timestamps,
which the log and stat checks use; App Store Connect refuses uploads without it since 2024-05-01,
[Apple](https://developer.apple.com/documentation/bundleresources/describing-use-of-required-reason-api)); purpose
strings for camera and microphone, because `gpui-mobile` links AVFoundation (`project.yml:48-52`)
`[INFERENCE: uploads that link these APIs without strings get flagged]`; the export-compliance answer for pile's
encryption ([Apple](https://developer.apple.com/documentation/security/complying-with-encryption-export-regulations));
a privacy policy URL for external testing and the store.

### 5.4 Signing, provisioning, the account

Paid Apple Developer account and `pile.quest` on Cloudflare exist (`PLAN-roadmap.md:159-160`). Have: Developer ID
Application and Apple Development identities (keychain). Need: Apple Distribution certificate; the App Store Connect app
record for `quest.pile`; an API key (Team, App Manager); later, capabilities as features need them (Associated Domains
for an `https` OAuth callback, Push Notifications for APNs, iCloud for an iCloud carrier). The Mac and the phone share
the bundle id `quest.pile`; fine for Developer ID, and it matters only if the Mac app ever goes to the App Store.

### 5.5 CI, judged against "no runners" (2026-10-18)

| Option | Cost | Can it run pile's gates? | Verdict |
|---|---|---|---|
| **`release.sh` on this Mac** (decided) | Free | All, including the iPhone benchmarks on the real phone | **Keep** |
| GitHub Actions, hosted macOS | $0.062/min for private repos ([GitHub](https://docs.github.com/en/billing/reference/actions-runner-pricing)); needs a remote and signing secrets in GitHub | Not the phone benchmarks | Not while one person works on pile |
| Xcode Cloud | 25 compute hours/month with the membership ([Apple](https://developer.apple.com/xcode-cloud/)); needs a hosted repo, Rust and XcodeGen installed in `ci_post_clone.sh` (the project isn't checked in, `ios.sh:16-18`) | The iPhone build and TestFlight upload; not the Mac bundle or phone benchmarks | Not now |
| Self-hosted runner on this Mac | Free | All | Adds nothing without a remote |

### 5.6 Channels and cadence

| Channel | Mac | iPhone | When |
|---|---|---|---|
| dev | Every commit, this Mac (exists) | `ios.sh device` | Always |
| nightly | Sparkle `nightly` (other Macs) | TestFlight internal | Once a day when there are commits and every gate passes |
| beta | Sparkle `beta` | TestFlight external | When others test |
| stable | Sparkle default | App Store | Later |

For now dev + nightly is enough. TestFlight needs build numbers that only go up: a date or `git rev-list --count HEAD`
(105 today), on both platforms, replacing the hash and the fixed `1`.

### 5.7 Crash reporting (D23)

D23 keeps parser faults from crashing pile and writes each to `.pile/faults/` (`PLAN-editor.md:758-761`;
`crates/pile/src/pad.rs:2211-2215`); the iPhone logs panics to the console only (`crates/pile-ios/src/lib.rs:35`).
No pile crash reports exist on this Mac (`~/Library/Logs/DiagnosticReports`).

| Option | Privacy | Verdict |
|---|---|---|
| **Local**: a panic hook writing to `.pile/faults/` on both platforms; on next launch, notice a crash report for pile and offer "Copy report" | Nothing leaves the device | **Now** |
| **Apple's**: TestFlight crash reports and tester feedback in App Store Connect; MetricKit crash diagnostics handed to the app on next launch (written to `.pile/faults/`) | Apple only, for testers who share | **Now**, comes with TestFlight |
| Sentry or similar | A third party gets stack traces, which can hold note text | No: "no telemetry" (`PLAN-roadmap.md:57`) |
| Own endpoint (a Worker on `pile.quest`), opt-in per report | Sahil's infrastructure | When other people use pile |

### 5.8 Sync format versions across devices

Nothing versions the format today: the manifest has no version (`lib.rs:59-67`), log records are a tagged enum
(`crates/pile-core/src/log.rs:157-159`), only the envelope says `pile1` (`crates/pile-sync/src/crypto.rs:14`). An older
build reads an unknown record kind as damage (`log.rs:394-401`): in another device's history it cuts that writer
there (reported, nothing merged after); **in its own log, a trailing one is cut off as a torn tail and a middle one
sets the file aside** (`log.rs:422-451, 924-941`). So installing an older build after a format change, or a phone a
release behind, can drop writing. Proposal for discussion:

1. Every manifest says which format it writes and the newest it reads; each segment starts with its format.
2. A device writes format N+1 only when every device seen in the bucket recently reads it; otherwise it keeps writing
   N and Settings says "Update pile on iPhone to turn on …".
3. Meeting a format it can't read, a device stops taking that writer's new chunks (its ledger stays), says "Update
   pile on this Mac to get iPhone's writing", and keeps writing its own.
4. A build that finds a newer format in its own log opens it read-only rather than treating it as damage.
5. Ship "reads N+1" in one release and "writes N+1" in the next (TestFlight internal has no review delay; external and
   App Store do, so readers go out first).
6. The merge's rules (tie-break and all) are part of the format: two engines merging the same edits differently
   break G4 between versions; the `merge` record hash alarm (`PLAN-sync.md:236-237`) would catch it, not prevent it.

## 6. Recommendation and first steps

1. **Back up now** (§4.6 step 1). No code.
2. **pile-sync fixes** (§3.7 items 1, 3, 5) and the iPhone background task (§3.6 G5); then push on a pause, ≤ every
   10 s (§3.3).
3. **A format version** (§5.8) before any build reaches another device through TestFlight or Sparkle.
4. **Cloudflare**: Sahil creates a private OAuth client (dashboard → Manage Account → OAuth clients; PKCE, `none` auth,
   redirect per §2.2); `GET /oauth/scopes` confirms the token scope; pile gets **Connect Cloudflare…** (§2.2), with
   bucket locks and a token per device. Keep "paste bucket details" as the fallback.
5. **Dry run on a copy**, then the real first sync and a restore check (§4.6 steps 2–4), then the phone.
6. **`scripts/release.sh`**: hardened runtime, notarization, monotonic build numbers; TestFlight internal with the
   privacy manifest, purpose strings and export answer.
7. Later: delta manifests and segment compaction; Sparkle (or own updater) when a second Mac appears; attachments;
   Sync 4; the Worker in his account for pokes and per-device keys.

Checks for the main agent: none (no code changed). The probe in `/tmp/pile-sync-probe` can be rerun:
`CARGO_TARGET_DIR=/tmp/pile-sync-probe/target cargo build --release` there, then
`./target/release/pile-sync-probe <push every s> <days> <edits a day>`.

## 7. Questions only Sahil can answer

1. **Who signs in with Cloudflare**: just you (a private client, no domain verification) or other people soon (public:
   verify `pile.quest`, permanent)?
2. **Per-device tokens minted by the Mac** (the phone never logs in to Cloudflare), or each device signs in itself?
3. Should pile keep a Cloudflare refresh token so adding or removing a device needs no browser, or consent each time?
4. **Locking history in the bucket** indefinitely: nothing in `c/` and `o/` can be deleted until you lift the lock in
   Cloudflare. Agreed?
5. **Cadence**: ~2 s after a pause, at most every 10 s, free at your volume (§3.5). Faster? Is seconds-fast Mac↔phone
   worth a Worker and Durable Object in your account?
6. Is "the phone catches up when you open it" enough, or should it refresh in the background when iOS allows?
7. **Backups**: did you know the journal has no copy anywhere else? Which do you want: Time Machine, pile's backup
   folder (where), both?
8. Should the rest of the Obsidian vault (1,559 notes in iCloud; the import took 614 days, once) come into the pile
   before the first sync, or stay in Obsidian?
9. Attachments (16.5 MB) in the first sync release, or after?
10. What's in the iPhone's own pile now: keep it and merge, or replace it with the Mac's?
11. **TestFlight internal** for your phone, making `quest.pile` permanent: go?
12. A second Mac or other people on the Mac soon (deciding when Sparkle and notarization matter)?
13. Is a remote for the repository (private GitHub) planned? CI and GitHub Releases depend on it; nothing else does.
14. Crash reports: local plus Apple's (TestFlight) only?
15. Which Cloudflare account, and should data stay in a jurisdiction (EU) or near you (APAC hint)?
16. The recovery phrase (`PLAN-sync.md:488`): with Cloudflare as the backbone, may the key sync through iCloud
    Keychain, or only a phrase you keep?
