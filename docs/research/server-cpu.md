# CPU per request on pile's Cloudflare server

The Phase 0 run (`sync-server.md`, the `phase0:cpu` line) put a 32 MiB write through the Worker and read a
CPU p99 of 40.34 ms from the analytics. The free plan allows 10 ms a request. This note finds where a request's
CPU goes, for every kind of request the server answers. It judges the ways of keeping that CPU small with
measured numbers and recommends one, under the same principles: no bucket key on any device, a server that
never reads content, write-once, immediate removal, the free tier.

**Short answer.** The 32 MiB write itself costs **1.2–2.7 ms**, the same as a 1 KiB write. The shipped Worker
already hands the request's stream to the R2 binding, and moving those bytes costs the Worker no measurable CPU
at any size up to 32 MiB. Reads are the same. The 40 ms was another invocation in the ±5 s window. A new
isolate's first request costs 12–32 ms here, and that is the likely source `[INFERENCE]`. What a request costs
is fixed: about 0.8 ms to enter the Worker, 0.2 ms for the Ed25519 check, and 0.9 ms for each call to the
Durable Object. The heaviest shipped request is the manifest write, at 4–7 ms, because it makes three object
calls. The only things that blow the budget are **reading a body into wasm or JS**: 6–45 ms per MiB. The shipped
Worker does that only for control bodies of at most 16 KiB. So there is nothing to restructure for CPU. The
limits that matter for large files are a different set: the request body cap, and how long an upload may take
before its signature is refused (§5).

## 1. The budget, as Cloudflare documents it

- "CPU time measures how long the CPU spends executing your Worker code. Waiting on network requests (such as
  `fetch()` calls, KV reads, or database queries) does **not** count toward CPU time." Free: 10 ms per HTTP
  request; Paid: 30 s by default, up to 5 min ([limits](https://developers.cloudflare.com/workers/platform/limits/#cpu-time)).
- "Each isolate has some built-in flexibility to allow for cases where your Worker infrequently runs over the
  configured limit. If your Worker starts hitting the limit consistently, its execution will be terminated
  according to the limit configured" (same page). A killed request gets error 1102; the analytics outcome is
  `exceededCpu`, which they report as `exceededResources`.
- The docs give no exact rule for "infrequently". §4.6 measures what happens.
- A Durable Object has its own budget of 30 s of CPU per incoming request, which each request resets
  ([DO limits](https://developers.cloudflare.com/durable-objects/platform/limits/)). So the object's work never
  counts against the Worker's 10 ms. The Worker's own waiting on the object costs nothing either.
- Streams: a Worker that "only forwards subrequest responses to the client verbatim without reading their body
  text" has body handling that "is already optimal"
  ([Streams](https://developers.cloudflare.com/workers/runtime-apis/streams/)). The measurements below show the
  same holds for handing `request.body` to the R2 binding.

## 2. How it was measured

- **The experiment build.** The `cpu` feature of `pile-server-worker` brings in `phase0`. Its file is
  `crates/pile-server-worker/src/cpu.rs`, wired in at `fetch.rs:40-43`. It adds `POST /phase0/cpu/<variant>`
  routes, and each route handles the request one way (table in the module doc). The shipped build is unchanged:
  without the feature, none of it is compiled.
- **The suite.** `cargo test -p pile-sync --test worker_cpu -- --ignored --nocapture`
  (`crates/pile-sync/tests/worker_cpu.rs`) deploys that build to a fresh `pile-poc-*` Worker and bucket with the
  guarded deploy tool. It sets up one device by the setup code and sends every request alone, at least 2.2 s
  after the one before. It reads `workersInvocationsAdaptive` (one row a second: `max { cpuTime wallTime
  responseBodySize }`, `avg { sampleInterval }`; `guard.rs:639-644`) and takes everything back. Every CPU route
  pads its answer to a size unique to the request, so the analytics row's response size says which request the
  row is.
- **Authorization on the experiment routes.** Each request is signed by the device, and the signature is
  checked every time. The device is asked of the Durable Object once per isolate (`auth` asks every time), so the
  other variants measure body handling rather than the control plane. The shipped routes (`shipped …` below)
  were sent by `ServerStore`, exactly as the app sends them.
- **Runs.** Four runs on 2026-10-30 (`pile-poc-vy9cwvg1`, `-ce356pi3`, `-tnuizygv`, `-9m65bc2a`), all taken
  back. Afterwards the deploy tool's `status` says: no `pile-poc-*` Workers, no buckets. Body sizes were 1 KiB,
  1 MiB, 8 MiB and 32 MiB of incompressible bytes.
- **Caveats.** The uplink fell to about 85 KB/s during runs 3 and 4, so a 32 MiB upload took 290–410 s. Sizes
  were then trimmed to 32 MiB once for the flat-cost ways and 8 MiB at most for the ways whose cost grows. The
  analytics sample at low volume too: one row had `sampleInterval` 10, and a few requests have no row
  ("–" below). Figures are in ms of CPU; every row's outcome was `success` unless the text says otherwise.

## 3. Measurements

### 3.1 Fixed costs (warm isolate)

| Request | What runs in the Worker | CPU ms (each sample) |
|---|---|---|
| `GET /v1/hello` (shipped, unsigned) | wasm entry, headers, URL, a JSON answer | 0.72, 0.78, 0.77, 0.96, 0.75, 0.65, 0.52, 1.21, 1.09, 1.19, 0.66 |
| `nothing` | + one Ed25519 check, padded JSON answer | 0.98, 1.21, 1.15, 1.21, 0.65, 0.77, 0.94, 1.32, 1.01, 1.16, 1.57, 0.98 |
| `auth` | + one Durable Object call (`/auth`: JSON out, JSON back) | 1.90, 2.66, 2.89, 1.95, 2.05, 2.01, 1.82, 2.83, 2.03, 2.52, 3.02, 1.88, 2.41, 1.61 |
| refused (an unknown device) | Ed25519 + the object's refusal | 1.68, 2.22, 2.41, 1.65, 2.13, 2.21, 2.39 |
| `verify`, 100 more checks | Ed25519 × 101 | 19.42, 17.80, 19.02, 16.14, 27.50, 17.45, 19.29, 17.60, 14.77 |
| `json`, 100 more round trips | `wire::Auth` to JSON and back × 100 | 2.47, 1.31, 1.36, 2.44, 1.40, 1.03, 2.34, 1.50, 1.61 |
| **A new isolate's first request** | wasm start (1.38 MB module) + the request | 15.8, 12.3, 16.0, 15.96, 16.77, 32.05; the deploy's hellos 6.9–7.7 |

From the medians: entering the Worker costs about **0.8 ms**, an Ed25519 check **0.17 ms**, a call to the
Durable Object **0.9 ms**, and a JSON round trip of a control message **~4 µs**. Every new isolate's first
request ran over 10 ms (12–32 ms). The first request after setup (`/v1/setup`) cost 15.2–17.4 ms in runs 2–4;
it is unknown whether that was a new isolate or the setup check itself.

### 3.2 A body passed to R2 as a stream, and read back

| Way | 1 KiB | 1 MiB | 8 MiB | 32 MiB |
|---|---|---|---|---|
| `put`: `request.body` to the binding, no options | 1.70, 1.86, 1.20, 2.12, 1.14 | 1.08, 1.36, 1.98, 1.33, 1.61 | 1.62, 1.33, 1.31 | 1.91 |
| `put-sha`: the shipped `R2::put_new` (`If-None-Match: *`, the signed SHA-256) | 2.68, 1.39, 1.47, 2.40, 1.61 | 1.29, 1.51, 1.38, 1.22, 1.48 | 1.45, 1.85, 1.72, 2.69 | 1.32 |
| `put-js`: the same `put`, made in JS | 2.75, 1.68, 1.51 | 1.43, 1.94, 1.56 | 2.66, 1.60 | 1.54 |
| `put-fixed`: piped through a `FixedLengthStream` | 3.96, 1.14, 1.69 | 1.71, 1.29, 2.18 | 1.52, 1.51 | 2.25 |
| `get`: R2's `body` as the response (as the gateway) | 3.93, 1.86, 2.31 | 1.30, 1.35 | 1.51, 1.69 | 1.45 |
| `mp-part`: a multipart part | | | 5.17, 1.46 | |

These figures include the Ed25519 check and wasm entry (§3.1). Size makes no difference: 32 MiB costs what
1 KiB costs. R2 checks the SHA-256 itself, at no CPU to the Worker. A multipart upload's `create` cost 2.03 ms
and its `complete` 2.77 ms. The Worker's wall time shows how the bytes arrive: 9.9–23.9 s for 32 MiB uploads
that the client took 290–411 s to send. Cloudflare's edge seems to hold the body and invoke the Worker once most
of it has arrived `[INFERENCE]` (§5 for what that does to signatures).

### 3.3 The shipped routes, as a device sends them (every request asks the Durable Object)

| Request | Object calls | CPU ms |
|---|---|---|
| `PUT /v1/o/c/…` 1 KiB | 1 | 4.48, 2.43 (and 16.77 on a new isolate) |
| `PUT /v1/o/c/…` 1 MiB | 1 | 3.12, 3.09, 3.52 |
| `GET /v1/o/c/…` 1 KiB | 1 | 2.96, 5.80 (and 32.05 on a new isolate) |
| `GET /v1/o/c/…` 1 MiB / 8 MiB | 1 | 3.60, 2.56, 3.65 / 3.81, 2.27 |
| `PUT /v1/o/m/<device>/<n>` (manifest) 1 KiB | 3 (`/auth`, `/manifest-begin`, `/manifests`) | 7.09, 4.02, 4.02 |
| `GET /v1/list?prefix=c/` | 1 | 3.87, 4.92, 2.67 |
| `GET /v1/devices` (a control call: body ≤ 16 KiB into wasm) | 1 | 2.82, 1.92, 2.30 |

There are no shipped figures for 8 MiB and 32 MiB puts. On the slow uplink those requests were refused as stale
or timed out (§5), not cut for CPU. Their cost is `put-sha`'s (§3.2) plus one object call. The 32 MiB get has
no analytics row.

A listing of `m/` that would answer 304 may, once a minute at most, have the Durable Object list `m/` itself and
compare it with what it knows (writing that went straight to the bucket, `control::BUCKET_CHECK`, 2026-10-31). That
runs inside the one `/auth` call the listing already makes, in the object (its own 30 s budget), so the Worker's
part is what it was, with one optional field more in the `/auth` JSON (§3.1: ~4 µs a round trip). When the look
finds a change, the listing answers in full: the `GET /v1/list` row's cost, measured above. Not measured on
Cloudflare: the object's CPU for a listing of `m/` (a pile's manifests: a few per device).

### 3.4 Reading the body (what the shipped Worker avoids)

| Way | 1 KiB | 1 MiB | 8 MiB | 32 MiB | ≈ per MiB |
|---|---|---|---|---|---|
| `buffer-js`: `request.arrayBuffer()` | 1.66, 0.94, 1.26 | 1.84, 1.72, 2.60 | 6.97, 6.04 | | 0.7 |
| `put-buffer`: `arrayBuffer()`, then `put` | 1.87, 1.30, 1.79 | 2.52, 2.11, 2.32 | 7.50, 6.98 | | 0.75 |
| `read-js`: a JS reader loop, bytes not copied | 1.82, 2.44, 1.01 | 6.41, 8.11, 9.26 | 47.41 | | 6 |
| `digest-js`: piped into `crypto.DigestStream` (SHA-256) | 1.67, 1.19, 0.88 | 18.96, 9.36, 9.85 | 82.24, 86.13 | | 10.5 |
| `copy`: copied chunk by chunk into wasm (the gateway's `Body::bytes`) | 1.66, 1.46, 0.99 | 19.64, 18.16, 17.87 | 135.95, 110.22, 141.41 | 607.10, 483.53 | 16 |
| `put-wasm`: into wasm, back out as a `Uint8Array`, `put` | 4.94, 3.68, 3.77 | 28.82, 35.00, 50.61 | 240.21 | | 30 |
| `sha-wasm`: into wasm, SHA-256 there | 10.01, 2.74, 3.51 | 150.72, 50.95, 45.32 | 383.06 | | 45 |
| `burn`: SHA-256 of 64 KiB in wasm, n times | n = 8, 16, 32, 64, 128: 4.94, 9.29, 19.24, 38.35, 84.02 | | | | 9.5 (hashing alone) |

Only `arrayBuffer()` stays cheap, and even it would spend 24 ms on 32 MiB. Anything that touches the bytes chunk
by chunk in the isolate costs 6–16 ms per MiB before any work is done on them. **The free plan's whole 10 ms is
gone after about half a megabyte copied into wasm.** The shipped server reads a body only for control calls
(`gateway.rs:280-286`, at most `MAX_CONTROL` = 16 KiB), which at this rate is about 0.25 ms.

### 3.5 Which plan, and how the limit was enforced

- **The account is on the free plan.** `subrequests` made 55 `fetch`es and stopped at the 51st: "50: Too many
  subrequests by single Worker invocation". That is the free plan's 50 (Paid allows 10,000).
- **Single overruns pass.** Before run 4's last minute, every request finished. That includes `copy` 32 MiB at
  607 and 484 ms, `sha-wasm` 8 MiB at 383 ms, `put-wasm` 8 MiB at 240 ms, and `burn` at 148, 291 and 504 ms.
  Run 4 had sent about 15 overrunning requests over 17 minutes by then.
- **Then it was strict.** The next `burn` (n = 2048) was cut at 107 ms with 1102 (`exceededResources`). Each
  of the next five overrunning requests was cut at **exactly 10.00 ms**, also with 1102.
- **Then every request failed.** After six kills, every request to that Worker failed with **error 1101**
  (`scriptThrewException`) at 0.6–1.1 ms of CPU, cheap ones included, until the run ended (10 requests).
  `[INFERENCE]` A CPU kill stops wasm mid-execution and leaves the instance's state broken. worker-build's
  reset shim (`js/shim.js`) only catches a panic or abort, so the isolate kept failing.

So the flexibility is real but spent per isolate. Once spent, the limit is exact. A kill can take the isolate's
later requests down with it. **No warm request may be designed to run over 10 ms**, not even sometimes. The one
overrun left is a new isolate's first request (12–32 ms). It comes once per isolate, which is what "infrequently"
allows `[INFERENCE]`.

## 4. Where the 40 ms came from

The Phase 0 suite reads every invocation in the ±5 s around its write and reports the highest CPU p99. On the
same build, the write costs 1.2–2.7 ms whatever its size (§3.2). The reads and puts on the shipped route cost
2.3–5.8 ms warm (§3.3). The only requests measured above 10 ms that weren't reading bodies were a new isolate's
first: 12–32 ms. The 40 ms row was another invocation in that window, most likely a first request on a new
isolate `[INFERENCE]`. The suite's figure can't say which.

## 5. Finding: long uploads are refused as stale

This isn't CPU, but it came up here, and it limits large bodies more than CPU does.

**The Worker checks a request only after its upload ends.** On a 32 MiB `put-js` the client spent 411 s
sending, and the Worker's wall time was 23.9 s. On `put` it was 384 s against 9.9 s. Each analytics row is
dated at the end of its upload, not the start. Cloudflare's edge appears to hold the body and invoke the
Worker once most of it has arrived `[INFERENCE]`. Either way, the signed time is checked against "now" at
invocation, so the gap between them is the whole upload time.

**The evidence (run 4, uplink about 85 KB/s):**

| Request | Client sent for | Refusal | Signed → checked |
|---|---|---|---|
| shipped `PUT c/…` 8 MiB, after `ServerStore`'s one retry | 58 s | "signed at 1793355339, the server's time is 1793355373 (stale)" | 34 s |
| shipped `PUT c/…` 8 MiB, after the retry | 60 s | "signed at 1793355389, the server's time is 1793355436 (stale)" | 47 s |
| `copy` 1 MiB (experiment route, the object asked) | 111 s | `stale`, 1793355827 → 1793355937 | 110 s |
| `copy` 1 MiB | 69 s | `stale`, 1793355983 → 1793356051 | 68 s |
| `copy` 8 MiB, sent just after an 8-minute upload that broke | 2.2 s | `stale`, 1793356554 → 1793356556 | **2 s** |

Every one of these is inside `replay::SKEW` (120 s, `replay.rs:26`), so it was the other rule that refused
them. A Durable Object that starts knows no nonces. It therefore takes nothing signed before its start, less
`GRACE` (2 s, `replay.rs:6-10`, `:28-30`). The last row was refused 2 s after signing, which only that floor
explains. The others fit the object being evicted while the body was in flight and woken by the request.
There are two separate causes:

- **The window.** An upload that takes longer than `SKEW` (120 s) is always refused. At 1 Mbit/s up, a 32 MiB
  chunk (`MAX_CHUNK`, `pile-sync/src/lib.rs:358`) takes about 270 s, and an 8 MiB one about 67 s.
- **The wake floor.** Any request signed more than about 2 s before it wakes the object is refused. That
  covers an upload of any size that outlives the object's idle eviction (seconds to tens of seconds;
  `sync-server.md`'s Phase 0 saw an eviction within a 30 s idle). It also covers a small request held up by
  a slow mobile network. A retry re-sends the whole body and can meet the same refusal.

### What the upload design should do about it

Main's proposal: a write-once put bound to its name, length and SHA-256 is harmless to replay (a second one
is 412). So an upload could carry a short-lived, one-time ticket instead of the ±120 s window. A fresh small
signed request gets the ticket, bound to name, length and hash, and valid for the upload's expected duration.
Replay protection stays strict for requests that change state otherwise (deletes, removals, the registry).

Judged:

- **The premise holds, within limits.** The signature binds method, target (so the name) and the body's
  SHA-256 (so its bytes and length; `request.rs`'s canonical form). The binding refuses a second write to a
  taken name. A replayed put therefore writes nothing new: 412, or the same bytes under the same name if the
  first never landed. The exception is a name that can be deleted. A replayed write of a deleted manifest
  (`m/…`) or probe would bring it back. So "harmless" is true for names the server never deletes: `c/`, `o/`,
  `j/`, and asset parts when they come. It isn't true for `m/` or `probe/`.
- **Removal stays immediate under any of these designs**, as long as the object checks at the put that the
  device is still active, as it does for every request today. Only the time check moves.
- **A ticket works, but costs a request.** Each upload becomes two requests: one more Worker request (~3 ms
  CPU, §3.3) and one more object request against the 100,000 a day. The object must also keep the tickets,
  in storage (they have to survive an eviction, which is the very case here), and mark each one used. For
  never-deleted names the one-time property buys nothing, because replays are already 412.
- **Simpler, and recommended for never-deleted names:** take a put to `c/`, `o/` or `j/` (or a future asset
  prefix) whatever its signed time's age up to a bound that scales with its length. For example
  `SKEW + Content-Length ÷ 16 KB/s`, which gives about 35 minutes for 32 MiB. Keep no nonce for it (a replay
  is 412) and apply no wake floor. The object still checks the device is active. This needs no extra request
  and no new state. A captured put is good for that bound only, and only for that one write.
- **Keep the ticket for large bodies to deletable names**, if any appear. Manifests are a few KiB and
  finish inside the window, so today none do.
- **The wake floor is a separate fix.** Requests that keep strict replay protection still lose to the
  2 s `GRACE` on a slow network. One fix: keep the nonces of the last `SKEW` in the object's storage, so a
  woken object needs no floor (one storage write a request). Another: a `GRACE` that covers the network's
  latency, accepting that a nonce seen just before an eviction can be replayed once within it. The
  non-idempotent requests (removals, registry writes) are already safe to repeat by design
  (`sync-server.md` §4.2), which limits what such a replay can do.

Until one of these lands, parts must finish inside the window on a slow uplink (§7, item 4).

### Fixed (2026-10-30)

Both parts landed as recommended (`sync-server.md`, "Slow uploads and the wake floor"):

- **The window.** A write to `c/`, `o/` or `j/` (`gateway::write_once_window`; future asset parts are to join it) is
  taken if signed no more than `SKEW + length ÷ 16,000 B/s` before (`replay::write_once_fresh`: 2,217 s for 32 MiB),
  keeps no nonce and meets no floor; the device must still be active. Everything else stays strict. Verus proves the
  window is exactly those names (G4) and that none of them can be removed or written over (N5), so a write sent again
  can only find its name taken.
- **The wake floor: stored nonces, not a larger grace.** The Durable Object stores every nonce it keeps before it
  answers and a woken instance takes them back (`Replay::resume`, proved to refuse exactly what was taken before, W3).
  A larger grace was rejected: a nonce seen just before an eviction could be taken again once within it, and the
  Quint model shows that bringing a removed manifest back (`uploadsLargeGrace`, must fail). Cost: one storage write
  per strict request; write-once writes add none.
- `/manifest-begin` is folded into `/auth` (§7, item 3): a manifest write asks the object twice.

So 32 MiB parts are no longer refused for time; their size is a question of retrying a broken upload on a phone.

## 6. The options, judged

| Option | CPU per request (measured) | Bucket key | Server reads content | Write-once | Removal immediate | Free tier | Verdict |
|---|---|---|---|---|---|---|---|
| **Stream the request body straight into R2 (shipped)** | 1.2–2.7 ms at 1 KiB–32 MiB; ~3 ms with the object call | None (binding) | No | Yes (`If-None-Match: *` at the binding, the signed SHA-256 checked by R2) | Yes (the object asked each request) | Yes | **Keep.** Already optimal: the bytes never enter wasm or JS |
| Passthrough in JS, only the decision in wasm (`put-js`) | 1.5–2.8 ms, the same | None | No | Yes | Yes | Yes | No gain: wasm-bindgen hands JS a reference to the stream, not its bytes. A second language for nothing |
| `FixedLengthStream` | 1.1–4.0 ms, the same | None | No | Yes | Yes | Yes | Only for a stream the Worker makes. `request.body` already has its length |
| Chunk large files into parts sized for CPU | Flat at every size, so no CPU-safe size exists to find | None | No | Yes, per part | Yes | Yes | **Parts, yes, for other reasons** (§5, §7); CPU doesn't set their size |
| R2 multipart through the binding | create 2.0, part 1.5–5.2, complete 2.8 ms | None | No | **No**: `uploadPart` takes no SHA-256 and `complete` no `onlyIf` ([API](https://developers.cloudflare.com/r2/api/workers/workers-api-reference/)); a completed upload can overwrite a name | Yes | Yes, but parts ≥ 5 MiB, uploads left 7 days, server state across requests | **No.** Independent content-addressed parts do the same, each one write-once and checked |
| Presigned direct upload (an R2 API token as a Worker secret) | `[INFERENCE: under 1 ms]`: SigV4 signing; bytes skip the Worker | **In the server**, as a bearer secret usable from anywhere; making it needs more account rights at setup | No | Possible: R2's `PutObject` honours `If-None-Match` atomically ([S3 API](https://developers.cloudflare.com/r2/api/s3/api/)), with the header signed | **No**: a URL issued before removal works until it expires ([presigned URLs](https://developers.cloudflare.com/r2/api/s3/presigned-urls/)) | Yes | **No for pile's own server.** Saves nothing measurable (the passthrough is already flat) and breaks "no key exists" and immediate removal. As `sync-server.md` §4.6 says, it suits a hosted service at scale |
| Work moved into the Durable Object | The object has its own 30 s a request | None | No | Yes | Yes | Yes (100,000 object requests a day) | Already where the device list is; nothing heavy is left in the Worker to move |
| Workers Paid ($5/month) | 30 s default | None | No | Yes | Yes | No | The escape hatch if a request kind ever needs more; none does |

## 7. Recommendation

1. **Keep the shipped design. It is the cheap one.** Bodies go from `request.body` to the binding and from R2's
   `body` to the response, untouched (`r2.rs`, `fetch.rs:78-94`). Warm, every shipped request kind is within
   2.3–7.1 ms. The 10 ms budget is never spent on bytes, at any size the request limits allow.
2. **Make "never read a body" a rule that's checked.** The only body read is a control call's, capped at
   16 KiB. A future route that reads, hashes, decrypts, resizes or parses a body would cost 6–45 ms per MiB.
   Once the per-isolate flexibility is used up, that request is cut at 10 ms and can leave the isolate failing
   (§3.5). The check belongs in the CPU suite: assert each shipped kind's warm median CPU stays under half the
   budget (5 ms), whatever the body size. Run it as Phase 0 runs, by hand and `--ignored`. **Built:**
   `worker_cpu.rs` `the_shipped_requests_stay_under_half_the_cpu_budget` (§9).
3. **Give the heaviest request some headroom.** A manifest write makes three object calls (4–7 ms). Folding
   `/manifest-begin` into `/auth` (one call that grants and stores the pending change) would save about 0.9 ms.
   **Done** (§5, "Fixed").
4. **Size parts by upload time, not CPU, and stop refusing slow uploads.** Signatures are checked after the
   upload (§5). Until the replay rules change, a part must arrive well inside 120 s on a slow uplink:
   **4 MiB parts** (about 34 s at 1 Mbit/s). By the same argument, `MAX_CHUNK`'s 32 MiB is too large for
   history chunks on a phone. The fix (§5) has two parts:
   - puts to never-deleted names take a signed time aged up to `SKEW + length ÷ 16 KB/s`, with no nonce or
     wake floor, the device still checked as active;
   - a ticket only if large bodies ever go to deletable names;
   - and, separately, the 2 s wake floor made to stop refusing requests signed just before a wake.

   This is `pile-protocol`'s and the gateway's to change; this note changes neither. **Done** (§5, "Fixed"):
   slow parts are no longer refused, so the 4 MiB limit above no longer applies.
5. **Don't build** a JS passthrough, `FixedLengthStream`, multipart, presigned URLs or temporary credentials for
   pile's own server. None lowers CPU that matters, and the last two give the server a bucket key and delay
   removal.
6. **The cold start is the one overrun left**: 12–32 ms on a new isolate's first request, with a 1.38 MB wasm
   module. It is allowed as infrequent `[INFERENCE]`. A smaller module (size-optimized build, fewer
   dependencies) would shrink it by an unmeasured amount. That's worth measuring before the bundle grows.

## 8. What it means for asset sync

- **CPU sets no size limit.** An image or file through the server costs what a 1 KiB chunk costs: about 3 ms
  for a warm write or read with its object call. The Worker never sees the bytes, so it can't hash, thumbnail
  or scan them (nor should it: it can't read them).
- **What sets the size:**
  - the replay window on a slow uplink (§5): parts of 4 MiB;
  - the request body cap: 100 MB on a Free or Pro zone, per the limits page; the server's `MAX_BODY` is 64 MiB;
  - retrying a part that failed on a phone.
- **The shape that fits the principles.** Each asset is sealed on the device and cut into fixed 4 MiB parts.
  Every part is a write-once, content-addressed object, with its SHA-256 signed and checked by R2, exactly
  like a chunk. A small sealed list of the parts goes with it. Upload resumes part by part, and identical
  parts are stored once. No server state spans requests, and removal stays immediate: each part's request asks
  the object.
- **Free-tier arithmetic.** A 1 GiB library is 256 parts: 256 Worker requests, 256 object requests and 256
  R2 writes. The 100,000 requests a day are not the constraint. R2's free storage is 10 GB-month, and that
  will be.

## 9. Rerunning

`cargo test -p pile-sync --test worker_cpu -- --ignored --nocapture`, with the credentials as for
`tests/worker.rs` plus *Account Analytics: Read*. Two tests, each on a `pile-poc-*` Worker of its own, taken back
after:

- `cpu_per_request_on_a_real_worker` (the `cpu` build's experiments) uploads about 200 MiB. It waits up to 30 minutes
  for the analytics (they were more than 10 minutes late once) before taking everything back, and keeps the waiting
  Worker up meanwhile. It writes every request and its row to `target/pile-poc/cpu-run.json` and the analytics rows
  to `cpu-run.rows.json`, and prints the table. The `burn` requests at the end are meant to exhaust the isolate's
  flexibility; the Worker fails from then on (§3.5), so they go last.
- `the_shipped_requests_stay_under_half_the_cpu_budget` (the shipped build) sends every kind the server answers,
  warm (three hellos first, outside the count): hello; chunk writes and reads at 1 KiB, 1 MiB and 8 MiB; manifest
  writes and removals; listings of `m/` and `c/`; the device list; a share's page and image written, read unsigned,
  taken down. It fails if any kind's median CPU at any size is 5 ms or more, or has no analytics row
  (`budget-run.json`). Not run in this change: it needs the account.
