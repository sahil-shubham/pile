# Sandboxing agent processes on macOS — Seatbelt, proxies, VMs, workspaces

Research snapshot, 2026-10-08. Sources: openai/codex codex-rs/sandboxing (Apache-2.0), anthropic sandbox-runtime (Apache-2.0), Claude Code sandboxing docs, Gemini CLI profiles, apple/containerization, birdcage, nono, reflink-copy, ../bhatti docs (krucible numbers). `[INFERENCE]` marks unverified guesses.

---

Date 2026-10-08. Everything below is cited to a URL, a file path or a tool result I observed. [INFERENCE] marks my guesses. I could not run shell commands (no bash tool), so I ran no live sandbox-exec experiments. Behavioural claims come from source, docs and issues.

## 1. Seatbelt / sandbox-exec

### 1.1 Status
- **Present locally.** /usr/bin/sandbox-exec exists on this machine. /usr/share/sandbox/ holds ~60 Apple `.sb` profiles (mDNSResponder.sb, mds.sb, quicklookd.sb…); I globbed it. /usr/lib/libsandbox.dylib is not on disk as a file, which is expected under the dyld shared cache [INFERENCE].
- **Deprecated but working.**
  - The man page has said DEPRECATED since ~2016, and it still works on Sequoia (https://github.com/zachmayer/skills/issues/185). The HN thread (https://news.ycombinator.com/item?id=47101200) says the banner is unchanged on macOS 26.3.
  - The gastown research doc says 'FULLY functional on Sequoia 15.x… Won't go away soon — Apple's own services depend on the kernel mechanism' (https://github.com/gastownhall/gastown/blob/main/docs/research/macos-sandbox-exec.md). It lists Claude Code, Codex, Bazel and Chromium as production users.
  - apple/containerization#737 (opened 2026-05-12, still open, last activity 2026-09-13) asks Apple for a timeline and a replacement. The only reply is a user filing Feedback FB24765111. No Apple statement. A user there measures a Linux VM fallback at ~800 ms and 128 MB+ per pod versus <5 ms for sandbox-exec.
- **No removal found.** My grep for sandbox-exec/seatbelt/sandbox_init in the macOS 26 release notes returned nothing. The macOS 27 notes only matched unrelated 'App Sandbox'/StoreKit lines. Absence from release notes is weak evidence.
- **Alternatives are not viable for a non-sandboxed CLI helper.** App Sandbox needs entitlements and a bundle; Endpoint Security needs an Apple-issued entitlement and a system extension (gastown doc §8; issue #737).
- **Two ways to apply a profile.**
  - `sandbox-exec` (CLI, prints `WARNING: sandbox-exec is deprecated` on stderr — #737).
  - The C `sandbox_init(profile, flags, &err)` / `sandbox_init_with_parameters`. It applies to the current process only, so it has to run in a `pre_exec` hook or the child itself must apply it. Octomind's macos.rs and birdcage use it. Its comment says 'sandbox_init remains stable across all macOS versions' (https://raw.githubusercontent.com/Muvon/octomind/9903c4576c7c2a17854bb9e79cd2b922c2db852d/src/sandbox/macos.rs) — that is an assertion, not an Apple guarantee. Both are the same kernel mechanism.
- **No nesting.** Seatbelt cannot be applied inside an already-sandboxed process. Evidence is Codex issues #30615 ('starts nested macOS sandbox-exec') and #15524 ('read-only… when nested under external sandbox'). I did not read them in full [INFERENCE on the exact failure mode]. This matters for BYO agents (see 6).

### 1.2 Codex CLI (Apache-2.0)
- **License.** `license = "Apache-2.0"` at codex-rs/Cargo.toml:169.
- **Files** (in codex-rs/sandboxing/src/, tree listing observed): seatbelt.rs (42 KB), seatbelt_base_policy.sbpl, seatbelt_network_policy.sbpl, seatbelt_preferences_policy.sbpl, seatbelt_read_only_platform_defaults.sbpl (7 KB), seatbelt_daemon.rs, seatbelt_scratch.rs, seatbelt_tests.rs (116 KB), seatbelt_network_tests.rs, seatbelt_tls_tests.rs, violation.rs, denial.rs, plus bwrap.rs / landlock.rs / windows.rs for other OSes. An older copy lives at codex-rs/core/src/seatbelt.rs.
- **Launch.**
  - `MACOS_PATH_TO_SEATBELT_EXECUTABLE = "/usr/bin/sandbox-exec"`. The comment says to use only /usr/bin to prevent PATH injection.
  - `create_seatbelt_command_args` returns `["-p", full_policy, "-DKEY=value"..., "--", cmd...]`. This is seatbelt.rs:1095-1102. So it is the CLI path with one SBPL string plus `-D` params, not pre_exec.
- **Base policy** (read in full).
  - `(deny default)`; `(allow process-exec)`, `(allow process-fork)`, `(allow signal (target same-sandbox))`, `(allow process-info* (target same-sandbox))`.
  - Write to /dev/null (character device only).
  - A `sysctl-read` allowlist: hw.ncpu, hw.memsize, kern.osversion, kern.version, hw.optional.arm.*, hw.perflevel*, etc.
  - `iokit-open` only for RootDomainUserClient.
  - `mach-lookup` for `com.apple.system.opendirectoryd.libinfo` and `com.apple.PowerManagement.control`.
  - `ipc-posix-sem`, a PyTorch KMP shm regex, and PTY rules (/dev/ptmx, /dev/ttysN).
  - The header says it is 'inspired by Chrome's sandbox policy'.
- **Filesystem parameterization.**
  - Reads use `(allow file-read* …)` with names `READABLE_ROOT_n`. Writes use `(allow file-write* …)` with `WRITABLE_ROOT_n`, each as a `(subpath (param "…"))` (seatbelt.rs:495-499). There are also `PROTECTED_ANCESTOR_n` params (:940).
  - For full-disk-write it emits `(allow file-write* (regex #"^/"))`, with the comment 'Allegedly, this is more permissive than (allow file-write*)' (:945-947).
  - Protected metadata names are denied inside writable roots: `.git` and similar via `PROTECTED_METADATA_PATH_NAMES`, using `(deny file-write* (regex …))` (:611-661).
  - It denies `system-fcntl` commands 80 and 110 (F_MAKECOMPRESSED, F_TRANSFEREXTENTS). These mutate files through read-only fds, bypassing file-write* (:1078-1082). That is a subtle bypass worth copying.
- **Network.**
  - Network off means the network policy is simply not appended.
  - With a managed proxy configured, the loopback ports are parsed from the HTTP(S)/ALL_PROXY env vars (`proxy_loopback_ports_from_env`, :63-95) and become `(allow network-outbound (remote ip "localhost:{port}"))` (:340-344).
  - Unix sockets are `(allow network-bind|network-outbound (… unix-socket (subpath (param KEY))))` (:297-300), or fully open for allow-all (:288-289).
  - With no proxy and network enabled, the fallback is plain `(allow network-outbound)(allow network-inbound)` (:369-370).
  - The `codex_network_proxy` crate does the domain policy.
  - Network policy file adds mach services: bsd.dirhelper, opendirectoryd.membership, SecurityServer, networkd, ocspd, trustd.agent, SystemConfiguration.{DNSConfiguration,configd}, plus `sysctl-read net.routetable`.
  - TLS for system libcurl needs `com.apple.TrustEvaluationAgent`, kept out of unix-only profiles (:~27).
- **Denial detection.** violation.rs does not tail the unified log. It keyword-matches command output: 'operation not permitted', 'permission denied', 'read-only file system', 'sandbox'. It skips exit codes 2/126/127 and snippets to 512 chars. This is heuristic; compare with sandbox-runtime below.
- **Known pain.** The gastown doc says Codex's `network_access=true` was silently ignored by seatbelt (Codex issues #6807, #10390 — cited secondhand).

### 1.3 Anthropic sandbox-runtime (Apache-2.0, TS, 5,466★)
- **Source.** https://github.com/anthropic-experimental/sandbox-runtime, also reachable as anthropics/sandbox-runtime. I read src/sandbox/macos-sandbox-utils.ts (1,665 lines). Docs: README and https://www.anthropic.com/engineering/claude-code-sandboxing.
- **Launch.** It wraps the command as `env <proxy env> /usr/bin/sandbox-exec -p <profile> <shell> …` (:1536-1539). It uses `-p` with the whole profile inline.
- **Profile skeleton** (:1022-1283).
  - `(version 1)`, `(deny default (with message "<logTag>"))`. The tag is `CMD64_<base64 command>_END_<session>_SBX`, which is how violations map back to commands.
  - `(allow process-exec)`, `process-fork`, `process-info*`/`signal` `(target same-sandbox)`.
  - mach-lookup is an explicit allowlist, not a wildcard. Examples: audio.systemsoundserver, distributed_notifications, FontObjectsServer, SecurityServer.
  - Optional: `trustd.agent` (enableWeakerNetworkIsolation, needed for Go TLS) and Apple Events (`appleevent-send`, `lsopen`, coreservicesd) when `allowAppleEvents`.
  - `iokit-open` for IOSurface/RootDomain, a sysctl allowlist, and `system-socket` only for `AF_SYSTEM` protocol 2.
- **Filesystem rules.**
  - Reads are deny-then-allow (allowRead beats denyRead). Writes are allow-only.
  - Because SBPL is last-match-wins, denies are re-emitted after allows (`lateReadDenyFilters`).
  - It adds `file-read-metadata` for directories so path traversal works.
  - It re-denies `file-write-unlink` for read-denied paths inside write roots. Otherwise `mv .env x; cat x` defeats the deny (#171, :~640-700).
  - Mandatory write denies in the cwd: DANGEROUS_FILES, dangerous dirs, `.git/hooks`, `.git/config` unless allowGitConfig.
- **Network** (:1201-1283).
  - Default: nothing. With a proxy: `(allow network-bind|network-inbound|network-outbound (… ip "localhost:<httpProxyPort>"))`, and the same for the SOCKS port.
  - allowLocalBinding opens `(allow network-outbound (remote ip "localhost:*"))`. The comment explains why they use `remote ip`: a `(local ip …)` filter on outbound matches the unbound source address and would admit every outbound connection.
  - Gotcha: Seatbelt's `localhost` filter does not match `::ffff:127.0.0.1`, so Java gets a JAVA_TOOL_OPTIONS agent injected (java-proxy-agent.ts).
  - Unix sockets: three separate rules are needed (system-socket AF_UNIX, network-bind local unix-socket, network-outbound remote unix-socket), each by path subpath/regex.
  - Proxy is HTTP CONNECT plus SOCKS5 on the host, started per session (http-proxy.ts, socks-proxy.ts). It filters on the requested hostname and, by default, does not terminate TLS (Claude docs, Security limitations). Optional TLS termination (`tlsTerminate`) enables credential masking. After allowlisting it resolves the hostname and refuses loopback/link-local/own-interface addresses (169.254.169.254 etc.).
- **Violation monitoring.** It spawns `log stream --predicate '(eventMessage ENDSWITH "<sessionSuffix>")' --style compact` (:~1585-1600). It finds lines containing `Sandbox:` and `deny`, extracts the details, decodes the CMD64 line back to the command, and filters noise (mDNSResponder, `mach-lookup com.apple.diagnosticd`, `analyticsd`). The result feeds a violation store.
- **Quirks.**
  - sandbox-exec rejects any string literal over ~1025 bytes ('Error reading string'), so regexes are chunked below 900 bytes (SBPL_STRING_MAX_BYTES).
  - Compiling thousands of path filters takes seconds.
  - Credential-file masking on macOS degrades to read-deny, since SBPL cannot redirect reads.
  - My own prior note, old pile's `require-not` form 'didn't work on macOS 14+'; sandbox-runtime still emits `(require-all … (require-not …))` in carveFilter. [INFERENCE: version-dependent or syntax-dependent; test on the target OS.]

### 1.4 Claude Code sandbox docs (https://code.claude.com/docs/en/sandboxing)
- **Defaults.**
  - Writes: the working directory, a per-user temp dir, and added directories.
  - Reads: 'most of the machine, including ~/.ssh and ~/.aws/credentials' unless denyRead is set.
  - Network: no direct route, a proxy with an initially empty allowlist.
  - Env vars inherited, including secrets, unless `credentials.envVars` deny/mask or CLAUDE_CODE_SUBPROCESS_ENV_SCRUB is set.
  - There is no built-in credential denylist.
  - The sandbox is off by default.
- **Protected paths** (write-denied even inside allowed dirs): .claude settings/skills/agents/commands/hooks, `.mcp.json`, .bashrc/.zshrc, .gitconfig, .vscode/.idea, `.git/hooks` and `.git/config`, bare-repo markers (HEAD/objects/refs). Reason: 'a command that could edit those files could … add a hook or MCP server that Claude Code runs outside the sandbox'.
- **Escape hatches.**
  - `dangerouslyDisableSandbox` (unsandboxed retry), gated by permission mode. `allowUnsandboxedCommands:false` disables it.
  - `excludedCommands`.
  - `filesystem.disabled`.
  - `allowAppleEvents`: 'removes code-execution isolation, since sandboxed commands can then launch other applications unsandboxed with no user prompt'.
  - `enableWeakerNetworkIsolation` (trustd), `allowLocalBinding`, `allowAllUnixSockets`.
  - `failIfUnavailable`: by default, if the sandbox cannot start Claude Code runs unsandboxed.
- **What is NOT covered.** 'The sandbox covers shell commands only. Claude's file tools, MCP servers, and hooks run outside it.' Also outside: local MCP servers, plugin monitors, LSP servers, statusline and apiKeyHelper; they 'run with your full access'. Read/Edit/WebFetch/WebSearch follow permission rules instead (denyRead does not stop the Read tool; allowedDomains does not limit WebFetch). The docs suggest running the whole Claude process in a container/VM (/docs/en/sandbox-environments) to cover these. The sandbox-runtime README does show wrapping an MCP server with `srt` in `.mcp.json`, so MCP sandboxing is opt-in per server.
- **Known failure modes (docs).** watchman is incompatible. Go CLIs (gh, gcloud, terraform) fail TLS verification under Seatbelt (needs trustd). `docker` is incompatible. `open`/`osascript` fail with -600 (Apple Events). Localhost services are unreachable unless allowLocalBinding. Linux is stronger than macOS on network (private netns).
- **Stated limitations.** Domain fronting and unmonitored TLS; Unix-socket grants such as docker.sock = host escape; broad write grants to PATH dirs or shell rc = privilege escalation; weaker nested mode on Linux; Apple Events.

### 1.5 Gemini CLI
- **Files.** Six profiles in packages/cli/src/utils/: sandbox-macos-{permissive,restrictive,strict}-{open,proxied}.sb, orchestrated by sandbox.ts (49 KB) and sandboxBuiltinProfiles.ts. I read permissive-proxied in full.
- **permissive-proxied.**
  - `(deny default)` with `(allow file-read*)` everywhere.
  - Writes only to `TARGET_DIR`, `TMP_DIR`, `CACHE_DIR`, `~/.npm`, `~/.cache`, `INCLUDE_DIR_0..4` (all `-D` params), plus /dev/null, stdout/stderr and PTYs.
  - Mach allowlist: sysmond, opendirectoryd, SecurityServer, networkd, ocspd, trustd, mDNSResponder, SystemConfiguration.
  - `(allow network-outbound (remote tcp "localhost:8877"))` only; the proxy command comes from GEMINI_SANDBOX_PROXY_COMMAND.
  - Explicit denies: Docker/colima/orbstack sockets, binaries and mach names; writes to ~/.gemini and credential files; reads of oauth_creds.json, mcp-oauth-tokens.json, .env…
  - Network-bind to `*:*` is allowed (dev servers).
- **open vs proxied.** The two are identical except for network rules; 'open' allows broad outbound.

### 1.6 Known bypasses and limitations
- **Children inherit** the policy (Codex base policy: 'child processes inherit the policy of their parent'). That is a feature, but a process that can reach an unsandboxed parent via IPC escapes.
- **Mach services** are the main hole. Every `mach-lookup` you allow is attack surface; sandbox-runtime and Codex both use explicit global-name allowlists. The Apple-Events path (`com.apple.coreservices.appleevents`, `lsopen`, coreservicesd) lets a sandboxed process ask `open` to launch an unsandboxed app.
- **Unix sockets:** an allowed docker.sock, or an ssh-agent / 1Password socket, equals full escape or credential access (Claude docs; Gemini blocks docker explicitly).
- **Keychain.** Reading the login keychain from a sandbox needs `com.apple.SecurityServer` mach-lookup. Codex and sandbox-runtime allow SecurityServer (for TLS cert info). So keychain access control then relies on the keychain's own ACL/prompt, not on Seatbelt. [INFERENCE: I did not test `security find-generic-password` under the profile.] Deny reads of ~/Library/Keychains/, and keep API keys out of the child's environment.
- **Env leak:** secrets in the parent environment pass to children unless scrubbed (Claude docs).
- **File-level subtleties:** rename-out-of-deny (`mv .env x`), and fcntl F_TRANSFEREXTENTS through read-only fds (Codex). Both are fixed in the profiles above.
- **Kernel-level limits** that sandbox-exec cannot address: raw `socket()` fd creation and Go-runtime Mach IPC (issue #737 reporter, 40/42 escape vectors blocked).
- **Opacity.** Denials surface as EPERM and the agent misreads them (my old-pile note: an EPERM on /dev/null was misdiagnosed as a network block — docs/research/old-pile-and-openrouter.md:36). Hence the log-stream monitor.
- **Last-match-wins** ordering is the whole policy language (old-pile note, same file).

## 2. Rust crates
| Crate | What | Verdict |
|---|---|---|
| `birdcage` (phylum-dev) | Cross-platform: Linux namespaces + macOS `sandbox_init`; API `Sandbox::add_exception(Read/WriteAndRead/ExecuteAndRead/Networking/Environment)` then `spawn(Command)` (src/macos.rs: profile `(deny default)` + `(allow mach*)` `(allow ipc*)` `(allow sysctl*)` `(allow system*)` `(system-network)`). 217★. | **License GPL-3.0** (GitHub API) — unusable for a non-GPL app. Last commits are Nov 2025 dependabot/CI only. Its default allows all mach/ipc, which is weaker than Codex/sandbox-runtime. README itself says it covers filesystem and network only. |
| `nono` (nolabs-ai/nono, formerly always-further) | Capability-based sandbox: `crates/nono` is policy-free (Landlock + Seatbelt), plus nono-cli, nono-proxy (network filtering + credential injection), C bindings. Apache-2.0, 4,390★, 297 forks, 230 open issues, created 2026-01-31, pushed 2026-10-05. | **Most promising off-the-shelf.** Young, very active, has a proxy. I did not read its Seatbelt generator, nor verify crates.io publication (crates.io API returned 403; docs.rs shows nono 0.6.0). Evaluate before adopting; the project is itself an agent product with its own CLI semantics. |
| Octomind `src/sandbox/macos.rs` | ~100-line `sandbox_init` FFI example, allow-default + deny-writes. | Apache-2.0 reference only; weak policy. |
| `bvisor` | Docs show a macOS 'Seatbelt (sandbox_init) confinement (scaffolding)' module. | Skip. |
| Codex `codex-sandboxing` | Apache-2.0 Rust, but depends on codex_protocol / codex_network_proxy / codex_utils_*. | Port the logic; do not depend. |

**Spawn approach.**
- **sandbox-exec spawn** (`Command::new("/usr/bin/sandbox-exec").args(["-p", &profile, "-D", ..., "--", prog])`). Pros: no unsafe, no private C API in your binary, profile compiled per child, params avoid string escaping (path injection: nono's AGENTS.md warns 'escape and validate data interpolated into Seatbelt profiles'; Octomind explicitly escapes `"`). Cons: banner on stderr, process-startup cost for large profiles, depends on a deprecated binary.
- **`sandbox_init` in `pre_exec`** (after fork, before exec). Pros: no deprecated binary and no banner. Cons: unsafe code in a forked child (async-signal-safety constraints), and the same API is also deprecated [INFERENCE: header deprecation; Octomind claims stability].
- **Recommendation.** Use the sandbox-exec path. It is what Codex, sandbox-runtime and Gemini do, so it is the best-trodden. Wrap it behind one function so a pre_exec/`sandbox_init_with_parameters` backend can be swapped in if Apple ever removes the binary.

## 3. Heavier isolation

### 3.1 Apple Containerization / `container`
- **What.** Swift package (apple/containerization, Apache-2.0, 8,965★) plus the `container` CLI (apple/container, 50,562★, Apache-2.0). Each container runs in its own lightweight VM via Virtualization.framework (README: 'Containerization executes each Linux container inside of its own lightweight virtual machine… sub-second start times'). Guest init is `vminitd` over vsock gRPC.
- **Requirements.** Apple silicon and macOS 26 ('We do not support older versions'). Xcode 26 to build. macOS 15 runs with limitations (no container-to-container networking).
- **API.** Swift-only; no Rust SDK. From Rust you would shell out to `container` (needs `container system start`, a launch agent plus XPC helpers) or write a Swift helper.
- **Memory.** Virtualization.framework has only partial ballooning. Memory freed in the guest is not returned to macOS; heavy containers need restarts (docs/technical-overview.md).
- **No published per-container startup or RSS figures** in the pages I read. 'Sub-second' is the only claim.
- **Distribution.** Requires users to install an Apple pkg to /usr/local and run a service. Poor fit for a self-contained notes app on day 1.

### 3.2 Virtualization.framework / libkrun
- Virtualization.framework is the low-level API (Swift/ObjC; Rust bindings exist but I did not evaluate them). libkrun is an in-process Rust VMM (HVF on macOS arm64, KVM on Linux), which krunvm wraps. A microvm-benchmarks run I found shows libkrun/krunvm roughly 10 ms faster than microsandbox on Linux metal; I did not read the absolute number.

### 3.3 bhatti / krucible (the user's project)
Read: docs/HANDOFF-krucible.md, docs/PLAN-perf-dx-review.md, docs/PLAN-krucible-productionization.md.
- **What it is.** A fork of libkrun (`libkrucible`, git submodule) with pause/resume, snapshot/restore, a control socket and block-root boot. The Go daemon spawns one cgo helper `bhatti-vmm` per sandbox and talks to it over a Unix domain socket. The helper needs the HVF entitlement. 'A plain `go build` strips the hypervisor entitlement… `hv_vm_create` fails' — always `make vmm` / codesign.
- **Numbers (PLAN-perf-dx-review.md:12-21, measured).**

| Metric | Value |
|---|---|
| exec `true`, SDK keep-alive over api.sock | **p50 1.2 ms** (min 0.8 ms) |
| exec `true`, CLI | p50 ~32 ms |
| create (cold boot, qcow2 CoW root) | 320–400 ms (boot→agent ≈312 ms with the lean kernel vs 610 ms with libkrunfw) |
| stop (snapshot a 512 MB VM to disk) | 538–937 ms |
| cold wake (exec on a stopped sandbox) | **77–142 ms** |
| destroy | 10–20 ms |
| file transfer | ~260 MB/s |
| warm wake, egress throughput, density (N warm sandboxes/host) | **unmeasured** |

  The per-sandbox memory number I can cite is the 512 MB snapshot in that stop row; there is no measured RSS/density in these docs.
- **Create-as-restore plan.** Projected 100–150 ms creates, sub-100 ms with a pinned snapshot (P2 #1).
- **Isolation features relevant to pile.**
  - `--mount host:guest[:ro]` is a live virtio-fs bind, N-writer, shared with the host. Memory-snapshot/fork of a mounted sandbox is refused because libkrun cannot restore virtio-fs.
  - Fork is an instant memory clone; `cloneFile` volumes give instant CoW on APFS.
  - qcow2 CoW root, about 0.5% overhead.
  - Per-sandbox token.
- **Network is the weak spot.** krucible uses TSI (transparent socket impersonation), where the guest uses the host's network stack and port namespace. 'A guest can't listen on a port the host already uses… a guest connect to such a port before a guest-local listener exists falls through to the host process.' Egress control is only planned (`krun_set_egress_policy`, P4+ track F). Today a krucible guest has the host's outbound reach, so pile would need its own proxy inside or in front of the guest, or wait for the egress policy. Also: sandboxes are 'outbound-only islands' (no guest→host gateway yet, §6a).
- **Secrets.** A cold bundle's memory.img contains guest RAM and thus secrets: 'the bundle is as sensitive as the live VM'.
- **Fit assessment.** It is a Go daemon (+cgo helper, +a submodule Rust VMM) targeting server use; the cross-arch matrix is green but it has 'zero CI/release coverage' for packaging (HANDOFF §5.12). Bundling it into a GPUI app means shipping a signed hypervisor-entitled helper, a kernel/rootfs image (>100 MB class [INFERENCE]), and a Go runtime. As an optional backend (the user opts in; pile talks to a local `bhatti` daemon over its Unix socket or the HTTP API) the cost is small and the isolation is genuinely strong. As the day-1 default it is too heavy.

## 4. Workspace isolation for concurrent threads

### 4.1 Delta (the user asked for this to be reverse-engineered)
In the existing docs/research/delta.md I only checked sandbox/worktree facts:
- Delta has **no sandbox and no permission system**: 'unrestricted access to the device' (delta.md:43). Roadmap lists sandboxing under 'next'.
- Its worktree is a **DeltaDB-backed Delta worktree**, 'NOT a git worktree' (delta.md:24), materialized as a 'checkout' under `.delta/worktrees/` or Delta storage, removed on archive and recreated on demand. Alternatives: Existing Local Checkout / Existing Git Worktree. `.agents/prepare` runs per new checkout; `.agents/linked` symlinks gitignored files such as .env.
- Subagents: Worker (isolated worktree, auto-merge on success), Scout (shared live worktree), Reviewer (isolated); max 4 per thread, 8 global.
- Isolation therefore protects *project files only*; a thread's shell can still touch anything. I did not inspect the installed /Applications/Delta.app binaries (present: Contents/MacOS/{delta-app,delta}, Helpers/delta-pty-helper); the delta-pty-helper name suggests PTY handling but no sandboxing [INFERENCE].

### 4.2 Claude Code, Codex, Cursor
- **Claude Code.** `claude --worktree <name>` creates `.claude/worktrees/<name>/` on branch `worktree-<name>` (https://code.claude.com/docs/en/worktrees.md). Subagents get `isolation: worktree`. `.worktreeinclude` (gitignore syntax) copies gitignored files such as .env into new worktrees. Worktrees take a `git worktree lock` while an agent runs. A periodic sweep removes unused ones. Worktree isolation is enforced by tool checks (edits to the main checkout are blocked; git redirects via -C/--git-dir/GIT_DIR are blocked), **not** by the OS: 'None of them tracks which files a shell command writes, so a command that writes into the main checkout… such as cp or a shell redirect, isn't refused'. Sandbox allows writes to the shared .git so `git commit` works.
- **Codex app / Cursor background agents.** Not fetched this round; AgentHub/agetor-style tools report one git worktree per task, and Codex and Cursor are widely described that way [INFERENCE — not verified from a primary source].
- **Codex (CLI).** Its writable roots are explicit: the sandbox policy supplies `WritableRoot`s, which become the `WRITABLE_ROOT_n` params above, so per-thread isolation is purely 'which roots you hand each run'.

### 4.3 APFS clonefile
- `reflink-copy` v0.1.30 uses `clonefile` on macOS (APFS): 'If src names a directory, the directory hierarchy is cloned as if each item was cloned individually' (https://docs.rs/reflink-copy/latest/reflink_copy/fn.reflink.html). Requires the target not to exist (it uses `create_new`). Requires the same APFS volume; otherwise it fails and you fall back to a plain copy.
- **Fit for pile.** A notes vault of markdown plus small attachments clones in near-constant time and costs disk only for changed blocks. A thread workspace = `clonefile(vault, ~/.pile/threads/<id>/ws)`. The agent edits the clone and pile shows a diff/proposal against the vault (matches the PLAN-roadmap proposal model and the Delta lesson in delta.md:66, 'give the agent a scratch/proposal copy or patch'). `krucible` already relies on the same primitive (`cloneFile — instant on APFS/btrfs`, HANDOFF §2).
- **Caveats.**
  - Cloning excludes nothing by default; skip large or sensitive subdirs yourself.
  - Time Machine, Spotlight and iCloud Drive interplay with ~/Library/Mobile Documents is unverified [INFERENCE]; keep clones outside iCloud paths.
  - Changes need a merge step (three-way for edited notes). That is not provided by clonefile.

### 4.4 Alternatives
- **git worktrees.** Best when the workspace is a git repo (code agents). Shares .git, cheap, familiar. Not suited to a non-git notes folder.
- **Overlay-like.** macOS has no overlayfs. Options are clonefile, virtio-fs plus qcow2 in a VM (krucible), or an app-level overlay in pile's own file tools (copy-on-write at the tool layer). For subprocess tools, only clonefile or git worktrees are practical.

## 5. Network isolation
- **Mechanism (both Codex and sandbox-runtime):** Seatbelt denies all `network-outbound` except `(remote ip "localhost:<proxyPort>")` (and optionally a SOCKS port). A host-side proxy that the child is pointed at via HTTP_PROXY/HTTPS_PROXY/ALL_PROXY enforces the domain allowlist. The sandbox-runtime proxy sits outside the sandbox and is the only egress. For DNS the child resolves via the proxy (CONNECT carries the hostname); direct getaddrinfo needs mDNSResponder, which neither allows — [INFERENCE: Gemini allows mDNSResponder mach lookup, which could open a DNS-tunnelling channel].
- **Proxy-unaware tools** (raw sockets, some Go/Java clients, anything ignoring HTTPS_PROXY) simply fail. Claude docs: 'What a tool can reach depends on whether it uses the proxy'. Java dual-stack needs an agent. Go TLS needs `trustd.agent`.
- **Limits.** Hostname-based filtering: no content inspection, so domain fronting and allowed-host exfiltration (e.g. posting to an allowed GitHub gist host) remain. The proxy must also block the local-address resolution trick (sandbox-runtime does).
- **Per-process.** Because the profile is per spawn, each thread/tool can have its own proxy port or its own allowlist, with the profile naming exactly that port. Ephemeral port per thread ⇒ one tool cannot talk to another thread's proxy.
- **Implication for MCP servers needing internet.** There are two routes. (a) Allowlist per server (api.github.com for a GitHub MCP, etc.), with first-use prompts routed to pile's UI the way Claude Code prompts for new domains. (b) For remote MCP servers over HTTP, do not spawn anything; the pile host makes the request and the allowlist is a host-side policy. Stdio MCP servers that call `npx`/`uvx` need registry hosts (registry.npmjs.org, pypi.org) at install time; pre-install outside the sandbox or allowlist narrowly. Servers that store OAuth tokens need a writable state dir (give each server its own `~/.pile/mcp/<name>/`). The most sensitive case is MCP servers that need localhost services — macOS needs `allowLocalBinding`-style rules, which expose every localhost port (Claude docs); prefer unix sockets by path.
- **Credentials.** Do not put API keys in the child's env. Claude's `mask` + TLS-terminating proxy substitutes real values only on outbound requests to chosen hosts. That requires a CA the child trusts. [INFERENCE] Pile can use the simpler pattern of having pile's own proxy inject an `Authorization` header for a named host, so the child never sees the key.

## 6. Recommended tiered sandbox design for pile day 1

**Principle:** everything that executes code you did not write runs as a spawned child under a Seatbelt profile generated from a typed policy. Everything pile itself does (reads/writes through the in-process tools) goes through the same policy object's path checks, so there is one definition of 'what this thread may touch'. NEVER rely on the model's judgement for the boundary.

### Tier 0 — in-process read-only tools (v0 Ask agent)
No subprocess, no sandbox. Enforce scope in code: canonicalize paths, reject symlinks that escape the vault, deny dotfiles named in a config list. This is what the roadmap's 'no shell tool' already implies; it needs no Seatbelt.

### Tier 1 — Seatbelt for every spawned child (day 1)
Covers skill scripts (`scripts/*`), stdio MCP servers, ACP agent processes (claude-code/codex adapters, fx), formatters and any later shell tool.

Per-thread `SandboxPolicy`:
- `write_roots`: `[thread_ws, thread_scratch (TMPDIR), tool_state_dir]`. For an ACP agent also its own state dir (e.g. ~/.codex, ~/.claude) because it must persist sessions. Be careful: giving write access to ~/.claude includes its settings/hooks/MCP list, which the tool will execute unsandboxed (Claude docs, protected paths). Prefer a per-thread copy of the agent's config dir.
- `read_roots`: `[thread_ws, system dirs (/usr, /bin, /System, /Library/Frameworks, /opt/homebrew read), the tool's install dir]`. Do NOT allow `/Users/<u>` broadly; use deny-by-default with explicit allows. Codex's base policy has no broad home read; Claude/Gemini allow almost all reads, which is weaker for secrets. Explicitly deny `~/.ssh ~/.aws ~/.gnupg ~/Library/Keychains ~/Library/Cookies ~/Library/Messages ~/.config/gh` etc. regardless. Old pile did this: docs/research/old-pile-and-openrouter.md:36.
- `deny_write_within_roots`: `.git/hooks`, `.git/config`, `.mcp.json`, `.pile/**/skills|hooks`, shell rc files. Copy sandbox-runtime's mandatory-denies idea.
- `net`: default `None` (profile contains no network rules, so DNS fails too). Opt-in `Proxy{port, allow:[domains]}` per tool; allow rules only to `localhost:<port>`.
- `unix_sockets`: none by default; never docker.sock, ssh-agent or 1Password sockets.
- `env`: start from an empty environment plus PATH, HOME=a per-thread fake home, TMPDIR, LANG. Pass only keys the tool declares; inject provider keys through the proxy, not env.
- `mach`: copy Codex's base list verbatim. Add the network list only when `net != None`; add trustd/TrustEvaluationAgent only for tools that need system TLS.
- Extras copied from Codex: deny `system-fcntl 80 110` and protect metadata names inside writable roots.

Launch via `/usr/bin/sandbox-exec -p <profile> -D WRITABLE_ROOT_0=… -- <cmd>` with **absolute** path (Codex's PATH-injection comment). Always `canonicalize` roots first (macOS /tmp→/private/tmp, /var→/private/var, so `subpath` on the symlink path silently matches nothing). Keep every `-D` value off the profile string to avoid injection.

**Violation UX:** run one shared `log stream --predicate 'eventMessage ENDSWITH "<session>_SBX"'` child (sandbox-runtime pattern) and tag each profile with `(with message "CMD64_<thread/tool id>_END_<session>_SBX")`. Surface a 'Allow this once / for this thread / never' card in the thread UI, and return a clear 'blocked by pile sandbox: <op> <path>' tool result so the model does not misdiagnose EPERM. Because a tool result can also leak internal paths, keep the detail to what the user already sees.

**Failure policy:** if sandbox-exec is missing or the profile fails to compile, refuse to start the child (fail closed). Do not copy Claude Code's default of running unsandboxed.

### Tier 1b — network proxy
One in-process proxy service (tokio/hyper, CONNECT + optional SOCKS5) with per-thread allowlist handles keyed by a proxy username/token. It resolves names itself and rejects loopback, link-local (169.254.169.254) and own-interface addresses. It logs every connect for the thread's activity log. The model-provider call (OpenRouter) is made by pile itself, not through this proxy, so a compromised tool can never read the API key or reach the provider with the key.

### Tier 2 — optional microVM (bhatti/krucible) for hostile or build-heavy workloads
Become a user-selectable profile: 'Run this thread's tools in a krucible sandbox'. Use only when the user has bhatti installed. Pile mounts the thread workspace via `--mount ws:/work` (live virtio-fs, so no copy), runs scripts via `exec` (1.2 ms warm-path API, ~100 ms cold wake), and relies on VM isolation for the host filesystem. Network: TSI = host stack, so enforce egress by a bhatti-side egress policy once it exists, or by running the Tier-1b proxy and only allowing it. Defer until egress policy ships.

### What runs where
| Component | Tier | Notes |
|---|---|---|
| Read-only vault tools, `read_skill`, thread search | 0 | In-process path checks. |
| Skill scripts | 1 | Offered only if the skill is enabled; cwd = thread ws; no net by default; script content hashed and shown in the approval. |
| Stdio MCP servers | 1 (per server) | Own state dir; declared domain allowlist; `allowedDomains` empty ⇒ offline. Pile, not the server, approves tool calls. |
| Remote MCP (HTTP) | 0 (host-side client) | Host makes requests; allowlist enforced in pile; OAuth tokens in Keychain, never in the child. |
| External ACP agents (Claude Code, Codex, Gemini, fx) | 1 coarse, or 2 | See nesting risk below. |
| Provider HTTP (OpenRouter/Ollama) | host | Never sandboxed; keys never leave pile. |
| Future shell tool | 1 + approval | Reuse the same policy; no separate path. |

### Multiple concurrent threads
Each thread gets: its own workspace (clonefile of the vault, or `git worktree add` for a code folder), its own scratch TMPDIR, its own proxy handle, its own sandbox policy instance and log tag. Policies share nothing writable. Merge back through a reviewed proposal (diff) rather than live co-editing. Worktrees/clones are cleaned at thread archive, unless dirty (copy Claude's 'keep if it has work' rule).

### Risks (design-specific)
1. **Nested sandboxes with BYO agents.** Codex and Claude Code try to sandbox their own shell. Wrapping them in pile's Seatbelt means the inner `sandbox-exec` likely fails (Codex issues #30615/#15524 show nesting trouble) [INFERENCE]. Options: run the external agent in its 'no sandbox / danger-full-access' mode inside pile's coarser sandbox, or forward its tool calls through ACP `terminal/*` and `fs/*` client methods so *pile* executes them (the ACP client approach in docs/research/fx-paperoll-acp.md:58). The latter keeps one sandbox and one approval path and is the more robust design.
2. **External agents need broad access to work** (network to a model API, auth files under ~). Coarse profile ⇒ weak isolation. Be honest in UI: show which tier an agent is in.
3. **Seatbelt deprecation.** Low near-term risk, nonzero long-term. Hide behind `trait ProcessSandbox` so a VM backend can replace it.
4. **Profile bugs are silent.** SBPL last-match-wins, ~1 KB literal limit, `localhost` vs IPv4-mapped IPv6, `require-not` quirks. Write real-kernel tests (old pile had tests/sandbox/kernel.test.ts). A CI job on macOS should run: write outside root fails, read ~/.ssh fails, connect to non-proxy host fails, `mv`-out-of-deny fails.
5. **MCP servers/skills editing their own config** to widen access (Claude's protected-path rationale). Make `.pile/` config, skills and MCP definitions read-only to every sandboxed child.
6. **Allowlist exfiltration** through allowed hosts. Keep allowlists minimal, per-tool, and never include broad hosting domains.
7. **Apple Events / `open`:** keep denied. Do not grant `allowAppleEvents`-equivalents.
8. **Keychain.** SecurityServer is required for TLS in many tools; assume a sandboxed child can query keychain items whose ACL permits it. Don't store pile secrets in generic-password items accessible to any process; use ACLs bound to pile's code signature.

## Implications for pile
- **Day-1 sandboxing is realistic and cheap**: ~300-500 lines of Rust to turn a `SandboxPolicy` into an SBPL string and `-D` params, copying Codex's base/network policies (Apache-2.0; keep license headers and a NOTICE entry) and sandbox-runtime's late-deny, rename-guard and log-tag tricks. It needs no extra runtime beyond the pile proxy. Do not depend on Node (sandbox-runtime) or on the Codex crates.
- **BYO tools/skills/MCP/agents becomes safe to offer** because the boundary is OS-enforced and independent of the loop. That removes the 'building our own loop prevents interop' objection from the security side: skills (SKILL.md folders, scripts under Tier 1), stdio MCP (Tier 1), HTTP MCP (host-side) and ACP agents (client-executed tools) all slot into one policy object.
- **The thread workspace is the unit of isolation.** Clonefile gives O(1) per-thread copies for a notes vault; git worktrees for code. Pile's own proposal/diff UI is the merge point. This also sidesteps Delta's lack of a sandbox: Delta isolates files but not the machine.
- **Treat bhatti/krucible as an optional strong-isolation backend,** not a dependency. Its numbers (exec 1.2 ms, cold wake ~100 ms, create ~350 ms) are good enough for interactive tool calls; its gaps (egress policy unshipped, TSI shares host network, packaging, Go daemon, HVF entitlement, snapshots contain secrets) argue for deferring.
- **Plan the approval UX around the sandbox:** sandboxed + in-policy = no prompt; policy widening (new domain, new path) = a prompt with 'once/this thread/always'; there is no `dangerouslyDisableSandbox`. This is the 84% prompt reduction Anthropic reports (https://www.anthropic.com/engineering/claude-code-sandboxing) without Claude Code's unsandboxed-retry hole.

## Open questions / risks
- **Does the installed macOS (26/27) still run `sandbox-exec -p … -D …` with every construct above?** I did not execute it (no shell tool). Needs a 20-line smoke test on this machine before committing: deny-default plus write-root, `(remote ip "localhost:PORT")`, `(param …)`, `(with message …)` plus `log stream`.
- `nono` quality: Seatbelt generator, proxy design, API stability (v0.x, 230 open issues, younger than 9 months). Worth a one-hour read before deciding to port vs depend.
- How do ACP agents behave when pile runs them under a coarse Seatbelt, and does Claude Code/Codex detect an outer sandbox and skip theirs? Codex has issues on nesting but I did not read them. Test with real adapters.
- Notes vault on iCloud Drive or a non-APFS volume: clonefile fails or behaves unexpectedly. Need a fallback (rsync-style copy or app-level COW) and a detection step.
- Merge semantics for clone-based workspaces: three-way merge for markdown edited concurrently by the user and a thread; no off-the-shelf piece.
- Whether `log stream` for sandbox denials needs special privileges or entitlements for a GUI app (sandbox-runtime and old pile do it from CLI processes). Unverified.
- DNS handling: with `net: Proxy`, tools that resolve names themselves will fail; need to confirm CONNECT-by-hostname works for all expected MCP servers and that no mDNSResponder allowance is required.
- Cursor background agents and Codex app worktree behaviour were not verified from primary sources.
- Memory/density of krucible and Apple `container` per sandbox is unmeasured/uncited; the krucible bench gap list says density is unmeasured.
- Distribution: shipping any bundled helper (proxy, optional bhatti) needs signing/notarization; App Sandbox for pile itself would block sandbox-exec of arbitrary profiles and must not be enabled [INFERENCE].