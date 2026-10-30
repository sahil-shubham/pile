# Code-level verification for pile: one tool, chosen by a pilot

Asked by Sahil, 2026-10-29: alongside Quint (the design level, `README.md`), verify pile's code line by line wherever
that can apply, so every claim about it is checked by a tool rather than argued. Two tools were piloted on the same
three pieces of pile's real code; four more were judged from their sources. Pilots: `pilots/code-level/`.

## The recommendation

**Verus**, on small, pure functions where data can be lost or let in, with the code that ships being the code that's
proved. Each verified function lives in a `verus!{}` block inside its crate, written in the subset Verus reads (byte
loops over `&[u8]` rather than `str::split`); a normal `cargo build` erases the proofs and compiles the function as
ordinary Rust through the `vstd` crate (checked: `vstd 0.0.0-2026-10-25-0158` builds with stable cargo 1.98.1 and 1.99.1).
What it calls and can't read (`serde_json`, `crc32c`, `base64`, `std::fs`) is named as a trusted spec, and every
trusted spec gets a property test, so it's checked by a tool too, to a sample.

**Kani is not adopted.** It is the only candidate that checks pile's code exactly as written, dependencies included,
and that is worth a lot; but on pile's code it didn't finish. Of 13 harnesses run, 1 verified (13 minutes); 10 gave
no answer within 25 to 40 minutes, 1 was stopped after 10, and 1 ran out of memory, at input sizes (a 4-byte name, a
16-byte nonce) far below the claims pile needs. Verus proved all three targets for inputs of **any** length, in
0.4 to 2.2 seconds each.

What this costs, said plainly:
- **Rewriting.** Each verified function is rewritten into Verus's subset, then replaces pile's version (after a
  benchmark: compiled code mustn't get slower). The pilot's proofs were about rewritten copies; since 2026-10-30
  `pile-protocol`'s and `pile-server`'s targets (orders 1, 2 and 5 below) are pile's own functions, proved by
  `scripts/check-verus.sh` (specs/README.md, Verus).
- **Proofs are 3 to 4 times the code** and change when the code does. 165 to 200 lines per target here, against
  40 to 70 lines of pile's code; 20 to 30 minutes each to write.
- **The trusted specs are assumptions.** A proof over `decode` is only as good as the spec saying a record's line has
  no newline in it; the property tests are what check that, not the proof.
- **Verus moves weekly and pins its compiler** (Rust 1.99.1 for proving; pile builds on stable, 1.98.1 here); its
  syntax changed under the pilot (`final(...)`). Pin it, bump on purpose.

## The pilot

Same three targets for both tools, all from pile's code as of 2026-10-29:

| | Target | Claims |
|---|---|---|
| (a) | `pile-protocol`: invite code (`invite.rs` `Invite::code`, `parse`), request headers (`lib.rs` `hex`, `unhex`, `b64`) | Round trip; no panic for any input; every invite pile makes has a code ≤ 152 characters (fits the QR code) |
| (b) | `pile-core` `log.rs`: `encode`, `decode`, `scan`, `Segment::append` | Every whole record is read back; a torn tail is cut exactly at the last whole record; no panic on any bytes; a failed append never joins the next line |
| (c) | `pile-server` `gateway.rs` + `pile-protocol` `names.rs` + `registry.rs` `auth` | Writes are write-once; a device removes only manifests under its own bound prefix (or a probe); no name with `.`, `..` or an empty part reaches the bucket; never the server's `s/` |

Each claim is tied to a guarantee (`docs/PLAN-guarantees.md`): (a) G8, (b) G1 and G3, (c) G6 and G8.

### Results

| | Kani 0.68.0 (pile's code as is) | Verus 0.2026.10.26 (rewritten into its subset) |
|---|---|---|
| (a) invite, headers | **None finished.** No answer within 25 min: nonce round trip (16 B), code ≤ 152 (75-byte address), round trip (12-byte address), `parse` of any text (64 B). Hex round trip (32 B): none within 29 min; `unhex` takes only what `hex` writes (66 B): stopped after 10 min by the run's time limit. Calibration: hex round trip of **2** bytes took 472 s (187 s CPU) | **Proved for every invite and every text**: code ≤ 152 for every address ≤ 75 bytes (I1), parse ∘ code = identity (I2), no panic in `parse` (I3). 10 verified, 1.9 s. base64 and `server_ok` trusted |
| (b) log | **1 of 4.** `Segment::append`, 2 lines, any short writes, full disk and failed cut-back: verified, 774 s. Timed out at 40 min: a record is one line and reads back (L1), torn tail cut at the last whole record (L2), any 18 bytes scan to whole records (L3) | **Proved for bytes of any length**: what `scan` keeps is whole verified lines back to back (S1); for any records then any torn tail, `scan` returns exactly those records and cuts at their end (S2). 9 verified, 1.3 s. `encode`/`decode` trusted (one axiom) |
| (c) names, gateway | **None finished.** The real `Gateway::handle` with spy bucket and control, any request: timed out at 25 min for 12-byte targets and for manifest-shaped names. `names::valid` alone, any 4-byte name: **CBMC out of memory** after 32 min | **Proved for every name**: no traversal (N1); a removal happens only for a manifest directly under the device's own bound prefix, or a probe (N3). 11 verified, 2.2 s. The async gateway itself can't be verified: only its decision, as a function |

Times were measured on this Mac (M4, 10 cores, 24 GB) while other agents ran builds and model checkers: load average
20 to 70. Kani's wall times are inflated by that; its CPU times (given where measured) are not, and they are still
minutes for inputs of 2 bytes. [INFERENCE] On an idle Linux CI runner Kani would be a few times faster; not the
hundreds of times faster that pile's input sizes need.

### What each needed

**Kani** checked unmodified code, with harnesses beside it:
- Harnesses: 14 written, 13 run, in 403 lines without comments, about 110 of them spies, stubs and generators
  (`pilots/code-level/kani/src/`: 8 for (a) and names, 2 for the gateway; 4 for (b) in
  `pilots/code-level/kani/pile-core-log-proofs.rs`, which ran as `crates/pile-core/src/log/proofs.rs` under
  `#[cfg(kani)]` and was taken out again). 10 to 40 lines each.
- Spies for `Bucket` and `Control`, and a stub for `request::verify` (`#[kani::stub]`): Ed25519 on symbolic bytes is
  hopeless for a bounded model checker, and isn't what (c) is about.
- A stub for `crc32c::crc32c`: the real one asks the CPU for its CRC instruction (`is_aarch64_feature_detected!`,
  which reads `sysctlbyname`), and Kani failed every log harness with `C string literal is not currently supported by
  Kani` until it was replaced by a bitwise CRC-32C. On x86 the same check uses `cpuid` [INFERENCE: also unsupported].
- Loop bounds by hand (`#[kani::unwind(n)]`); too small fails with `unwinding assertion loop 0`.
- What it would have checked that Verus can't: the real `serde_json`, `base64`, `str::split`, `format!` and the async
  gateway. Where it got stuck is exactly there: `String` built a `char` at a time, `str::split`, base64 and JSON
  parsing over symbolic bytes. Measured on 4 symbolic ASCII bytes: counting `/` with a byte loop verifies in 1.3 s;
  `s.split('/').count()` takes 207 s (203 s CPU). `names::valid_prefix` calls `split` inside a closure over `split`.
  [INFERENCE] The cause is the standard library's string search reading words at a time (`core::slice::memchr`).

**Verus** checked rewritten code:
- `&str`, `str::split`, `split_once`, iterator adaptors, `format!`, `String::from_utf8`, `trim` and `async` aren't in
  its subset. Names became byte loops; the gateway's removal became a function `deletes(name, bound)`; the log's
  record became an opaque `u64`; the invite's text became bytes.
- Trusted, as uninterpreted functions with axioms: `encode`/`decode` (one axiom: a record's line has no newline and
  decodes back), `b64`/`unb64` (length 4n/3 rounded up; decoding reads it back), `server_ok`.
- Sizes (lines without comments or blanks; pile's code in brackets): names and removal 163 (≈ 50), log scan 198
  (≈ 70), invite 170 (≈ 40). Proof effort: one induction lemma (`lines(a + b) = lines(a) + lines(b)`), loop
  invariants, and `assert … =~= …` hints; the solver did the rest.
- Time to write: about 25 minutes per target, 3 to 6 failed runs each. Every failure was a missing hint, mostly a
  loop forgetting a fact from before it (Verus loops see only their invariant).

### How failures look

Both pilots carry injected bugs (`--cfg` flags in the Verus files' headers).

- **Verus** names the property and the exit it fails at, never a trace:
  ```
  error: postcondition not satisfied
     --> names.rs:183:9
  183 | /         d ==> (bound matches Some(b) && b@.len() == 35 && b@ == name@.subrange(0, 35) && manifest_spec(name@))
  …   | failed this postcondition
  ```
  (`--cfg bug_any_bound`: any device with a bound prefix may remove any manifest.) `--cfg bug_max_server` (an
  address one byte longer) fails I1 at `code`'s `ensures`; `--cfg bug_next_at_newline` (the next line starts at the
  newline) fails S1 at the loop, plus `resource limit (rlimit) exceeded`: a wrong program sometimes shows as the
  solver giving up rather than a clean "false". Telling "the code is wrong" from "the proof needs a hint" takes
  thought, as in the earlier Verus pilot (`verus.md`).
- **Kani** names the failed check and its source line, and can write the failing input as a unit test
  (`--concrete-playback=print`). In this pilot the failures that appeared were the tool's, not pile's: `C string
  literal is not currently supported by Kani`, `unwinding assertion loop 0`, `CBMC timed out`, `CBMC appears to have run
  out of memory`.

### Cost

| | Kani | Verus |
|---|---|---|
| Install | 850 MB in `~/.cache/pile-formal/kani` (bundle 353 MB, its pinned nightly-2026-08-21 464 MB, front end); plus a cargo registry while building pile under it (~450 MB at peak) | 770 MB in `~/.cache/pile-formal/verus` (release 326 MB, pinned Rust 1.99.1 445 MB) |
| Run, these targets | 13 to 40+ minutes each, or no answer | 0.4 to 2.2 s per file (the lower at load 5, the higher at load 20+) |
| CI | [INFERENCE] Not viable per change at these sizes; a nightly job at best | Seconds; per change. Cache both toolchains |
| In the crates | `#[cfg(kani)]` modules beside the code; nothing in the build | `verus!{}` around the verified functions; `vstd` becomes a dependency of each such crate |
| Maintenance | Harnesses rarely change; bounds and stubs need tuning when code grows | Proofs change with the code; the solver can become unstable after a release |
| Health (2026) | AWS; 3,604 stars; 72 commits in the last 30 days; releases slowed: 0.67 (Jan), 0.68 (Sep) ([releases](https://github.com/model-checking/kani/releases)). Used for Firecracker ([blog](https://model-checking.github.io/kani-verifier-blog/2023/08/31/using-kani-to-validate-security-boundaries-in-aws-firecracker.html)) and the Rust standard library challenge ([verify-rust-std](https://github.com/model-checking/verify-rust-std)) | Microsoft/CMU and others; 3,498 stars; weekly releases; used by Amazon for Nitro ([Amazon Science, 2026-08-31](https://www.amazon.science/blog/developing-provably-correct-rust-code-with-verus)), Asterinas, Atmosphere, Anvil, verified-storage (`verus.md`) |

## The others, judged from their sources

Not piloted: none would change the choice between "checks the code as is" and "proves it for every input".

| Tool | What it is | State (2026) | For pile |
|---|---|---|---|
| **Creusot** | Proofs of Rust via Why3 ([repo](https://github.com/creusot-rs/creusot)) | Active: v0.14 (Oct 2026), 228 commits in 30 days, 1,948 stars; LGPL-2.1. Needs OCaml (opam), Why3 and its solvers. Precedent: CreuSAT, a verified SAT solver | Same kind of tool as Verus (contracts, a subset, rewriting) with a heavier toolchain and no storage precedent. Verus wins on pile's targets and on the earlier save pilot |
| **Prusti** | Proofs of Rust via Viper, ETH ([repo](https://github.com/prusti/prusti)) | Active again: moved to its own organisation, 223 commits in six months, near-daily releases; still calls itself "a prototype verifier" | Proves absence of panics and overflow with little annotation, which is attractive; functional specs over our byte loops are where Verus has more users. Revisit if it leaves prototype status |
| **Flux** | Refinement types for Rust ([repo](https://github.com/flux-rs/flux)) | Active (55 commits in 30 days), no releases; used to verify Tock's process isolation (TickTock, [SOSP '25](https://dl.acm.org/doi/pdf/10.1145/3731569.3764856)) | Good at index bounds and array invariants with light annotations; weak at "this parser returns exactly these records", which is what (b) and (c) need |
| **ESBMC (Rust)** | SMT-based bounded model checker; Rust front end since 2024 ([repo](https://github.com/esbmc/esbmc)) | Very active (v8.6, Oct 2026); Rust front end described as newer than Kani's, with k-induction Kani lacks ([survey](https://arxiv.org/html/2605.26169v1)) | The same approach as Kani, so the same wall on string-heavy code [INFERENCE]; k-induction could prove some loops unbounded, but its Rust support has the least use of all |

## Where Verus applies in pile, and in what order

Rule for picking a function: it decides whether data is kept, found, or let in; it's small and pure (or can be split
so its decision is); and a wrong answer is silent. Everything else stays with tests, fuzzing, Quint and Shuttle.

| Order | Crate | Functions | Claim (guarantee) | Trusted | Note |
|---|---|---|---|---|---|
| 1 | `pile-protocol` | `names::valid`, `valid_prefix`, `kind`; `hex`, `unhex` | No traversal; a manifest's prefix is its first 35 bytes; hex round trips (G6, G8) | Nothing | Done 2026-10-30: N1, N2, H1, H2 (specs/README.md, Verus) |
| 2 | `pile-server` | The gateway's decisions, split out of `Gateway::answer` as plain functions: which `Op` a write or removal asks for, by name kind; the `s/` filter and cursor in `page`; `Registry::auth`'s prefix check | Write-once; removal only under the device's own prefix; `s/` never listed (G6, G8) | `Bucket`, `Control` (the async shells stay tested, and replayed by Quint traces) | Done 2026-10-30 for the decisions and the prefix check: G1–G3, P1, N3, N4; the `s/` filter in `page` not yet |
| 3 | `pile-core` `log.rs` | `scan`; the cut in `DocLog::load` (keeps `bytes[..good_len]`, or `ends[applied - 1]`); `Segment::append` over the `Sink` trait | Every flushed record read back; a torn tail cut at a record boundary; a failed append never joins the next (G1, G3) | `encode`/`decode` (crc32c, serde_json); `Sink`'s `write`, `len`, `set_len` | Pilot done for `scan`; property test for the codec axiom (any text, newlines included) |
| 4 | `pile-core` `save.rs`, `doc.rs` | The save order (`save::replace`, `Doc::save_unless_changed`, `create_page`), over FsSeam's `disk` seam | The page never holds text the log can't reproduce; acknowledged means durable (G1, G2) | The seam's operations, specified as the macOS crash model (the same one Quint's `save.qnt` uses) | Done 2026-10-30 (`save/order.rs`, `save/crash.rs`): S1–S3 for `write_atomic`, `replace`, `write_new`, `rename_new`, after every step. The one weaker case is explicit: `rename_new`'s copy fallback (no `RENAME_EXCL`, no hard links) can leave part of the text at a page that didn't exist. Rows 3 (log `scan`, the cut in `DocLog::load`, `Segment::append`) done the same day: L1–L4 |
| 5 | `pile-protocol` | `Invite::code`/`parse`; `replay` (the nonce window); `request::signable` and the `Pile-Time` parse | Invite round trip and ≤ 152; a nonce is taken once within the window (G8) | base64, `server_ok`'s string handling until rewritten, Ed25519 | Done 2026-10-30: I1–I3, W1, W2, R1, R2; W1 found a replay taken again after the clock went back (fixed) |
| 6 | `pile-merge` | `OpLog::mark`, `push`, `rollback`; `OpLog::check`'s structural rules; `Span::split` | A rejected edit changes nothing; a malformed edit is refused (G6) | — | `Span::split` done 2026-10-30 (M1). `mark`/`push`/`rollback` and `check` left unverified, for now: `by_writer` is a `BTreeMap<Writer, Vec<Lv>>` keyed by an external type, so vstd's map specification needs a trusted `obeys_cmp::<Writer>` axiom; this vstd's `Map::new` takes a finite `Set`, so the "each writer's edits are what the entries say" invariant has to be stated point by point; and `check` calls `contains` (a `BinaryHeap` walk vstd doesn't specify), `windows`, `sort_unstable` and builds `Rejected` values of external types, each needing a wrapper. A first attempt at `mark`/`push`/`rollback` (invariant plus a ghost snapshot in `Mark`) was written but didn't verify within the time given and was reverted. The walk and convergence stay with the exhaustive checks and two oracles (`README.md`); a convergence proof remains Lean's |

Judged and left out:
- **`pile-markdown`, `pile-editor`, layout**: none of G1–G8; huge input spaces and moving specs. Fuzzing and
  oracles stay.
- **`log::apply`, `diff`, `undo` and the editor offsets (UTF-8 boundaries)**: they work on `String` by byte offsets
  with char-boundary checks, and Verus's string support is thin (a `str` is a sequence of chars to it). Rewriting them
  over `Vec<u8>` would change hot code for a claim the property tests (`diff_then_apply_reproduces_the_target`)
  already check well. Revisit after 1–4.
- **`pile-sync`'s protocol, the writer thread**: Quint and Shuttle (`README.md`). Verus can prove a local safety rule
  there (a rolled-back manifest is never applied) once the decision is a function; not before.

## How to run the pilots

```sh
# Verus (each file stands alone; the header lists its --cfg bugs)
export RUSTUP_HOME=~/.cache/pile-formal/verus/rustup
~/.cache/pile-formal/verus/verus-arm64-macos/verus docs/research/formal/pilots/code-level/verus/names.rs

# Kani (a crate outside the workspace, on pile's unmodified pile-protocol and pile-server)
source ~/.cache/pile-formal/kani/env.sh     # KANI_HOME, RUSTUP_HOME, CARGO_HOME, PATH: all under the cache
cd docs/research/formal/pilots/code-level/kani
cargo kani -Z unstable-options -Z stubbing -Z async-lib --harness-timeout 25m -j 3 --output-format terse
```

The log harnesses need to be inside `pile-core` (they call private functions): copy
`pilots/code-level/kani/pile-core-log-proofs.rs` to `crates/pile-core/src/log/proofs.rs`, add `#[cfg(kani)] mod
proofs;` to `log.rs` and `cfg(kani)` to `pile-core`'s `check-cfg`, then `cargo kani -p pile-core -Z stubbing`.

To remove the Kani toolchain: `rm -rf ~/.cache/pile-formal/kani` (850 MB).

## Facts vs inference

- **Measured or observed:** every result, time, size and error text above; the Kani and Verus versions and installs;
  that Verus code builds with stable cargo through `vstd`; repository activity (GitHub API, 2026-10-29).
- **Sourced:** maturity and users (links above).
- **[INFERENCE]:** Kani's speed on an idle Linux machine; why `str` code is costly for it; that ESBMC hits the same
  wall; CI cost at scale. (That `vstd` builds for `wasm32` was an inference here; since checked: the Worker builds
  with `pile-protocol`'s and `pile-server`'s proofs in it, and its bundle and stand-in Cloudflare tests pass.)
