# Releasing pile

A release is a `v<version>` tag. Pushing one runs `.github/workflows/release.yml`, which builds pile for macOS
on GitHub's Macs, signs and notarizes it, and then, once you approve, publishes it: the files go to the
Cloudflare R2 bucket `pile-releases` that pile.quest serves, are downloaded back through pile.quest and checked,
and only then does `latest.json`, what running piles poll, name the new version. A draft GitHub Release keeps
a copy of the files. People download from pile.quest, not from GitHub.

macOS is the only platform released for now; Linux and Windows join when they build.

## What ships

| File | What it is |
|---|---|
| `pile-macos-universal.dmg` | What people download: `pile.app` beside a link to Applications |
| `pile-macos-universal.app.tar.gz` | What the in-app updater downloads: `pile.app` alone |
| `<file>.minisig` | A minisign signature of each, trusted comment `pile <version> <file>` |
| `SHA256SUMS`, `SHA256SUMS.minisig` | The files' SHA-256, and its signature |
| `latest.json` | Version, date, notes, and each file's name, SHA-256, size and signature |

They live in the bucket as `releases/<version>/<file>` (with that version's `latest.json`), and the current
`latest.json` at the bucket's root. pile.quest serves them as `https://pile.quest/download/<version>/<file>`
and `https://pile.quest/releases/latest.json`; a version's files never change once uploaded.

Both macOS files hold the same `pile.app`: one universal binary (arm64 and x86_64) for macOS 14 or later,
signed with the Developer ID and the hardened runtime (no entitlements: pile has no JIT, loads no plug-ins,
sends no Apple Events, keeps its secrets in the login keychain), notarized and stapled. The DMG is signed,
notarized and stapled too. Its `CFBundleShortVersionString` is Cargo.toml's version and its `CFBundleVersion`
the number of commits up to the release. It's built with `PILE_RELEASE=1`, which is what makes a pile check
pile.quest for updates by itself; builds from `scripts/bundle.sh` don't.

## Cutting a release

1. Change the version: `[workspace.package] version` in `Cargo.toml`, then `cargo update --workspace` for
   `Cargo.lock`, in an ordinary commit.
2. Write the release's notes under `## Unreleased` in `CHANGELOG.md`: short Markdown, which pile shows when
   it offers the update.
3. `scripts/release.sh` (or `scripts/release.sh 0.1.0`, which checks that Cargo.toml says so). It needs a clean
   working tree and a Cargo.lock that matches; it turns `## Unreleased` into `## 0.1.0 (<date>)` under a fresh
   `## Unreleased`, commits that, and tags `v0.1.0` with the notes as the tag's message.
4. `git push --atomic origin HEAD v0.1.0`.
5. The workflow runs:
   - `version`: the tag must be Cargo.toml's version.
   - `mac-arm64` and `mac-x86_64`, side by side: `scripts/dist-macos.sh build <arch>`; the arm64 job also
     builds pile's server (`pile-server.bundle`) and `THIRD-PARTY-NOTICES.html` (`scripts/dist-macos.sh resources`).
   - `mac-package`: `scripts/dist-macos.sh package`, in the `signing` environment.
   - `mac-smoke`: the DMG's `pile.app` checked by Gatekeeper and run (`pile history`, which opens no window) on
     an Apple silicon Mac and an Intel one; the tarball unpacked and its signature checked.
   - `publish`, in the `release` environment, waits for your approval. Then `scripts/release-manifest.sh`
     signs everything and writes `latest.json`; `scripts/publish-r2.sh --assets-only` uploads
     `releases/<version>/`; `scripts/verify-published.sh` downloads each file through pile.quest and checks its
     size, SHA-256 and signature; `scripts/publish-r2.sh --flip` points `latest.json` at the version; and a
     draft GitHub Release gets the files and the notes.
6. Within five minutes (the cache on `latest.json`) pile.quest offers the new version and running piles find
   it. Publish the draft GitHub Release, or leave it a draft.

A dry run: Actions → Release → Run workflow, on `main`. It builds, signs, notarizes and smoke-tests, and
publishes nothing. It's also what fills the build caches a tag's run starts from (a tag's own cache is for
that tag alone).

When a job fails, **Re-run failed jobs**: the jobs before it keep their files. Once `publish` has uploaded a
version, only those same files can go up under it again, so a release that has to be rebuilt takes a new
version.

`latest.json` never moves back to an older version: a re-run for an old tag fails at that step. To go back
on purpose, `PILE_FORCE_LATEST=1 scripts/publish-r2.sh 0.1.0 --flip` points it at `releases/0.1.0/latest.json`
from the bucket. A pile already on a newer version stays there; new downloads get 0.1.0.

## What to set up, once

All of it is under the repository's **Settings**. The R2 bucket `pile-releases` is the one pile.quest's
Worker reads (`wrangler.jsonc`); if it doesn't exist yet, `npx wrangler r2 bucket create pile-releases`.

### Environment `signing`

**Environments → New environment** `signing`. Deployment branches and tags: **Selected branches and tags**,
add the branch `main` and the tag pattern `v*`. No reviewer: it only signs. Its secrets
(`gh secret set <NAME> --env signing`):

| Secret | What |
|---|---|
| `APPLE_CERT_P12_BASE64` | The "Developer ID Application: Sahil Shubham (A8D4TQHF42)" certificate with its private key, a `.p12`, base64 |
| `APPLE_CERT_PASSWORD` | The password that `.p12` was exported with |
| `APPLE_API_KEY_P8_BASE64` | An App Store Connect API key (`AuthKey_<id>.p8`), base64 |
| `APPLE_API_KEY_ID` | That key's ID |
| `APPLE_API_ISSUER` | The issuer ID shown above the list of keys |

- The certificate: Keychain Access → My Certificates → right-click "Developer ID Application: Sahil Shubham
  (A8D4TQHF42)" → Export, as `pile.p12` with a password. Then
  `base64 -i pile.p12 | gh secret set APPLE_CERT_P12_BASE64 --env signing`,
  `gh secret set APPLE_CERT_PASSWORD --env signing`, and delete `pile.p12`. The certificate is valid until
  2031-07-03; every release must be signed by the same team (A8D4TQHF42), as installed piles only take an
  update signed like themselves.
- The API key: App Store Connect → Users and Access → Integrations → App Store Connect API → Team Keys → +,
  access **Developer**. Download the `.p8` (it can be downloaded only once), then
  `base64 -i AuthKey_<id>.p8 | gh secret set APPLE_API_KEY_P8_BASE64 --env signing`,
  `gh secret set APPLE_API_KEY_ID --env signing` (the `<id>`) and `gh secret set APPLE_API_ISSUER --env signing`.

### Environment `release`

**Environments → New environment** `release`. **Required reviewers**: yourself, with "Prevent self-review"
left off. Deployment branches and tags: **Selected branches and tags**, the tag pattern `v*` only. Its
secrets (`gh secret set <NAME> --env release`):

| Secret | What |
|---|---|
| `PILE_MINISIGN_KEY` | The minisign secret key, unencrypted: the file's contents |
| `R2_ACCOUNT_ID` | The Cloudflare account ID (R2's overview page) |
| `R2_ACCESS_KEY_ID` | An R2 API token's access key ID |
| `R2_SECRET_ACCESS_KEY` | That token's secret access key |

- The minisign key: the pair is `~/.config/pile/minisign.key` and `.pub`, and the public half is `PUBLIC_KEY` in
  `crates/pile-update/src/lib.rs`, which every installed pile trusts. `gh secret set PILE_MINISIGN_KEY --env
  release < ~/.config/pile/minisign.key`. Keep a copy of that file somewhere safe and offline: without it no
  installed pile takes another update. `scripts/release-manifest.sh` checks every signature against
  `PUBLIC_KEY`, so a release signed with any other key stops before anything is uploaded. A new pair
  (`minisign -G -W -p minisign.pub -s minisign.key`) means a new `PUBLIC_KEY` in the app, and piles from before
  it would have to be updated by hand.
- The R2 token: R2 → Manage API tokens → Create API token, permission **Object Read & Write**, applied to the
  `pile-releases` bucket only. It shows the access key ID and the secret once.

### Variable `PILE_CLOUDFLARE_CLIENT_ID` (optional)

**Secrets and variables → Actions → Variables**, or `gh variable set PILE_CLOUDFLARE_CLIENT_ID`. The OAuth
client that Settings' Sign in with Cloudflare uses is the one in `.cargo/config.toml`; this variable, when set,
replaces it in release builds. Leave it unset to ship `.cargo/config.toml`'s.

## From this Mac, without CI

- `scripts/dist-macos.sh` builds both architectures and packages them into `target/dist/`. It signs with the
  Developer ID in the keychain (or `PILE_SIGN_IDENTITY`) and skips notarization unless it has credentials: run
  `xcrun notarytool store-credentials pile --key AuthKey_<id>.p8 --key-id <id> --issuer <issuer>` once, then
  `PILE_NOTARY_PROFILE=pile scripts/dist-macos.sh`. Where `CI` is set it refuses to skip notarization.
- `PILE_DIST_ARCHS=aarch64 scripts/dist-macos.sh` builds and packages the arm64 slice alone: a quicker check
  of the packaging, never a release. On an M4 that took 7 minutes from a cold `target/`, peaking at 5.1 GB of
  memory in the fat-LTO link (GitHub's Macs have 7 GB; if the link runs out, set
  `CARGO_PROFILE_RELEASE_LTO: thin` in `release.yml`'s `env`).
- `scripts/release-manifest.sh 0.1.0` signs `target/dist/` with `~/.config/pile/minisign.key` and writes
  `latest.json`.
- `R2_ACCOUNT_ID=… R2_ACCESS_KEY_ID=… R2_SECRET_ACCESS_KEY=… scripts/publish-r2.sh 0.1.0` uploads, checks the
  files through pile.quest and points `latest.json` at them, as CI's three steps do, with curl, jq and minisign.

## CI

`.github/workflows/ci.yml` runs on every pull request and every push to `main`:

- `portable` (Ubuntu 24.04, Rust 1.98, the MSRV): `cargo deny check licenses` (`deny.toml`), the tests of the
  crates that don't draw (less `this_mac_has_a_machine_id`, which needs macOS), and the Worker built as
  pile.app carries it.
- `macos` (Xcode 27): clippy with warnings as errors on `pile` and `pile-editor`, the Intel slice type-checked,
  and every test in the workspace. The test targets that draw with Metal off screen (those calling
  `gpui_kit::platform::current_headless_renderer`) run only when the runner has a Metal device: the job
  prints which device it found and warns when there's none.

Dependencies are updated by hand, in commits on `main`: GitHub's Dependabot only raises alerts for known
vulnerabilities and never opens pull requests.
Every action is pinned to a commit.
