# What pile sync offers, who pays for it, and what the bucket promises: research for discussion

Research snapshot, 2026-10-27, for discussion with Sahil. Nothing is decided and no code changed. Every price and limit
links to the page it came from, read today; repo facts carry a `file:line`. `[INFERENCE]` marks what I reasoned or
estimated but didn't verify. This isn't legal advice; the GDPR points in §5 are worth a lawyer's hour before a hosted
service launches.

Where this starts (from the brief and the repo):

- pile stays open source (workspace licence Apache-2.0, `Cargo.toml:11`). Sahil wants income: funding development,
  or a hand-held setup for people who can't do it alone.
- Today's sync: every device keeps the whole pile; each device's encrypted edit history goes to an R2 bucket the user
  owns, set up by **Sign in with Cloudflare** (`crates/pile-sync/src/cloudflare.rs`).
- Sign-in locks `c/` (history chunks), `o/` (snapshots) and `j/` (notes of which device took which link)
  **indefinitely** (`cloudflare.rs:918-922`, `PILE_LOCKS` at `cloudflare.rs:1116-1120`). Manifests (`m/`) aren't
  locked; each device deletes its own beyond the newest ten (`lib.rs:340`, `lib.rs:1308-1310`).
- Not yet synced: images and other files, deleting a page (other devices keep it), thread places; and no recovery
  phrase exists, so "lose every device and the bucket can't be read" (`docs/PLAN-sync.md:529-531`).
- The encryption key is in the Keychain as `…ThisDeviceOnly`: "never carried by a backup to another phone"
  (`docs/PLAN-sync.md:575-576`). So iCloud backups of a phone don't save the key either.
- Settings tells the user today: "Its history is locked: nothing pile wrote there can be removed or replaced."
  (`crates/pile/src/settings_page.rs:852`). §5 shows where that sentence goes too far.

---

## 0. The short version

1. **How others earn.** Two models fit pile. *Free app, paid hosted service*: Obsidian Sync $4/month billed yearly,
   Joplin Cloud from €2.40/month, Anytype from $4/month, Standard Notes $90/year, Ente from $29.88/year, Plausible
   from $9/month, Nabu Casa $6.50/month. *Optional supporter payment*: Obsidian Catalyst $25 once, Immich $25 per
   person, Logseq backers $5/month. Everyone who encrypts end to end says the same hard thing: forget the password and
   nobody can get your data back. Most offer a recovery key or an emergency kit for that reason.
2. **Paths.** (a) Bring your own Cloudflare stays free and stays the default. (b) A hosted **pile Sync** is cheap to
   run: $0.10–0.81 per user per month in R2 charges, with sync's polling (Class A requests) costing more than storage.
   At $48/year that leaves 65–85% after payment fees. (c) Paid setup help is a small, honest way to earn money while
   (b) is being built. Order: (c) now, (b) once the backup prerequisites below exist.
3. **Promises.** Today the bucket can promise **devices** and **history**. It can't promise **backup** until four
   things exist: a recovery kit; images and other files in the bucket; restoring onto a new device from the kit
   alone, practised in a test; and pages edited in other apps (Obsidian) reaching the bucket without being opened in
   pile. It never promises **storage relief**: every device keeps the whole pile.
4. **Shares.** Never from the sync bucket. On bring-your-own, a second, public bucket needs a domain on Cloudflare,
   which most people don't have, or Cloudflare's test address (`r2.dev`), which Cloudflare says isn't for real use.
   The hosted path solves this cleanly: shares on `pile.quest` from one public bucket Sahil runs.
5. **The lock.** Keep it indefinite on `c/`, `o/`, `j/`. A time-limited lock ("90 days") protects only the newest
   writing: anyone holding a device's key could still delete everything older, which is most of the history. Instead,
   give the user a way to lift the lock (one consent, with plain words) so deleting, closing an account and GDPR
   erasure all stay possible. Correct the Settings sentence: "pile can't remove it" is true, "nothing can" isn't.

---

## 1. How open-source and local-first tools make money, and what they promise about storage

### 1.1 The field (read 2026-10-27)

| Tool | Open source? | Free | Paid | Storage and history in the paid tier | Encryption | Forgotten password |
|---|---|---|---|---|---|---|
| **Obsidian** | No: the app is free but closed (`obsidianmd/obsidian-releases` publishes builds, no source licence) | The whole app, "no sign-up required" ([pricing](https://obsidian.md/pricing)) | **Sync** $4/user/month yearly, $5 monthly. **Publish** $8/site/month yearly, $10 monthly. **Catalyst** $25 once (beta builds, badge). **Commercial** $50/user/year, optional: "You are not *required* to pay" ([pricing](https://obsidian.md/pricing)) | Standard: 1 vault, 1 GB, 5 MB files, **1 month** history. Plus: 10 vaults, 10–100 GB, 200 MB files, **12 months** history. History and attachments count against storage ([plans](https://raw.githubusercontent.com/obsidianmd/obsidian-help/master/en/Obsidian%20Sync/Plans%20and%20storage%20limits.md)) | End to end by default (AES-256-GCM, scrypt), or "standard" with an Obsidian-held key. The server sees which device uploaded what and when, and which encrypted path maps to which encrypted content ([security](https://raw.githubusercontent.com/obsidianmd/obsidian-help/master/en/Obsidian%20Sync/Security%20and%20privacy.md)) | "Your data remains encrypted and unusable forever. We're not able to recover your password." Their fix: start a new remote vault from a device that still has the notes (same page) |
| **Logseq** | Yes, AGPL-3.0 | The app | Sync is open only to Open Collective **backers $5/month** and **sponsors $15/month** while in beta ([Open Collective](https://opencollective.com/logseq), [setup post](https://blog.logseq.com/how-to-setup-and-use-logseq-sync)); new DB-version sync opened to monthly backers on 2026-07-13 ([update](https://opencollective.com/logseq/updates/logseq-db-beta-and-rtc-sync-are-ready-for-all-active-monthly-backers)) | Not published | A per-graph password, separate from the account password | "You can't change it later (nor can we change the password for you)" ([setup post](https://blog.logseq.com/how-to-setup-and-use-logseq-sync)) |
| **Standard Notes** (Proton since 2024, [blog](https://standardnotes.com/blog/joining-forces-with-proton)) | Yes, AGPL-3.0 | End-to-end-encrypted sync on unlimited devices, plain-text notes | **Productivity $90/year**, **Professional $120/year** ([plans](https://standardnotes.com/plans)). Self-hosters buy an "offline subscription" to unlock paid features ([help](https://standardnotes.com/help/48/can-i-use-extensions-with-a-self-hosted-server)) | History: free = current session only, Productivity 1 year, Professional unlimited; Professional adds 100 GB of files ([plans](https://standardnotes.com/plans)) | XChaCha20-Poly1305, keys derived from the password ([help](https://standardnotes.com/help/3/how-does-standard-notes-secure-my-notes)) | "Password resets are simply not possible" ([help](https://standardnotes.com/help/6/i-ve-forgotten-my-password-what-should-i-do)) |
| **Joplin** | Apps AGPL-3.0; Joplin Server under a "Personal Use License" ([LICENSE](https://raw.githubusercontent.com/laurent22/joplin/dev/LICENSE)) | The apps, and sync through your own Nextcloud, **S3**, WebDAV, Dropbox, OneDrive or a folder ([sync help](https://joplinapp.org/help/apps/sync/)) | **Joplin Cloud** Basic €2.99/month (€28.69/year), Pro €5.99 (€57.48/year), Pro 100 GB €9.99, Teams €7.99/user ([plans](https://joplinapp.org/plans/)) | Basic 2 GB, 10 MB per item; Pro 30 GB; 100 GB tier. Paid tiers also publish notes to the web ([plans](https://joplinapp.org/plans/)) | Optional end to end, behind a master password ([E2EE](https://joplinapp.org/help/apps/sync/e2ee/)) | "For security reason, it cannot be recovered" (same page) |
| **Anytype** | Source-available, not OSI open source: "Any Source Available License 1.0" ([LICENSE](https://raw.githubusercontent.com/anyproto/anytype-ts/main/LICENSE.md)) | The app; 100 MB of remote storage | **Plus $4/month** (1 GB), **Pro $8** (10 GB), **Ultra $16** (100 GB); yearly 20% off. Desktop and web pay through Stripe, phones through the App Store or Play Store. Self-hosting your own network needs no membership ([pricing](https://anytype.io/pricing)) | Storage only; no history tiers published | End to end; a 12-word recovery phrase made on the device is the master key ([FAQ](https://anytype.io/faq)) | The recovery phrase is the only way back `[INFERENCE from the FAQ wording]` |
| **Bitwarden** | Yes, AGPL-3.0 plus a Bitwarden Licence for business code ([LICENSE](https://raw.githubusercontent.com/bitwarden/server/main/LICENSE.txt)) | Unlimited devices and passwords, self-hosting | **Premium $19.80/year**, **Families $47.88/year** for 6 people; Teams $4, Enterprise $6 per user per month ([pricing](https://bitwarden.com/pricing/)) | 5 GB of file attachments with Premium | "Zero-knowledge encryption" | "Bitwarden has no way to access, retrieve, or reset your master password." Ways back: another logged-in device, a hint, **emergency access** (a trusted person), an organisation's account recovery, an encryption-capable passkey. They publish a "security readiness kit" ([help](https://bitwarden.com/help/forgot-master-password/)) |
| **Ente** (photos) | Yes, AGPL-3.0 | **10 GB free forever**, self-hosting | 50 GB $29.88/year, 200 GB $59.88, 1 TB $119.88, 2 TB $239.88; a family of 5 shares one plan ([pricing](https://ente.com/#pricing)) | Storage; "stored in 3 locations" (same page) | End to end | A **24-word recovery key** is "the only way to recover your account"; support "CANNOT provide or regenerate" it. "Legacy contacts" are a second way in ([FAQ](https://ente.io/help/photos/faq/security-and-privacy)) |
| **Tailscale** (not storage) | Client and the community control server Headscale are BSD-3-Clause | Personal: up to 6 users, unlimited devices, "free forever" | Standard $8, Premium $18 per user per month ([pricing](https://tailscale.com/pricing)) | — | — | — |
| **Plausible** (not storage) | Yes, AGPL-3.0 | Community Edition: self-host it yourself; released twice a year; some features held back "to help support the project's long-term sustainability" ([self-hosted](https://plausible.io/self-hosted-web-analytics)) | Cloud from **$9/month** ([home](https://plausible.io/)). "Our only source of funding is the managed cloud service" ([self-hosted](https://plausible.io/self-hosted-web-analytics)) | — | — | — |
| **Home Assistant / Nabu Casa** | Home Assistant is open source | Everything at home | **$6.50/month or $65/year**: remote access, **offsite backups**, voice; "funds the development" ([pricing](https://www.nabucasa.com/pricing/)) | One backup, the latest | Cloud backups are always encrypted; at setup you download an **emergency kit** with the key ([emergency kit](https://www.home-assistant.io/more-info/backup-emergency-kit)) | Without the key "there is no way to restore the backup" ([forum, quoting the docs](https://community.home-assistant.io/t/lost-my-backup-key/882425)) |
| **Immich** (photos, self-hosted only) | Yes | Everything | Voluntary lifetime "product key": **$25** per person, **$100** per server ([blog](https://immich.app/blog/immich-product-keys), [buy](https://buy.immich.app/)) | — | — | — |

### 1.2 What the field shows

- **The app is free everywhere. People pay for a service that costs money to run**: sync storage (Obsidian, Joplin,
  Anytype, Standard Notes, Ente), hosting (Plausible, Nabu Casa) or publishing (Obsidian Publish, Joplin Cloud). The
  self-host path stays free; the paid one buys convenience. Plausible says it outright: hosting is the only income.
- **Supporter payments exist but are small and optional**: Catalyst $25 once, Immich $25/$100, Logseq $5/$15 a month.
  Logseq gates sync behind its donation tiers, a halfway house between a donation and a product.
- **Paid tiers grow storage and history together.** Obsidian keeps 1 or 12 months; Standard Notes 1 year or
  unlimited. Nobody sells "every version forever" as standard. pile's indefinite lock is already more generous than
  anyone's paid tier.
- **Everyone with end-to-end encryption says the same hard sentence**, usually in a help article people only find
  after the loss. The better ones put a **recovery key or emergency kit** into setup (Ente, Anytype, Home Assistant)
  or add a person who can get you back in (Bitwarden emergency access, Ente legacy contacts).
- **Encryption metadata is a place pile is already ahead**: Obsidian says its server sees which encrypted path holds
  which encrypted content, and who uploaded it when. pile's names are keyed hashes and each object's sealed contents
  are bound to its logical name (`docs/PLAN-sync.md:185`, `crates/pile-sync/src/crypto.rs`).
- **Phones pay through the store.** Anytype takes App Store and Play payments on phones and Stripe on desktop.

### 1.3 Recommendation, and what Sahil must decide

**Recommendation:** pile's money should come from a **hosted pile Sync** (the Obsidian/Joplin/Plausible model),
helped early on by **paid setup** and an optional **supporter** payment. The app, bring-your-own sync and importing
stay free. Make the recovery kit part of every setup screen, as Ente and Home Assistant do, not a help article.

**Sahil decides:**
1. Is income a hosted service (recurring, operational work), paid help (time for money), donations, or a mix?
2. Is any feature reserved for paying users (Plausible holds some back from self-hosters; Standard Notes sells an
   "offline subscription")? My suggestion: no. Charge for hosting and help, not for features in an open-source app.
3. The server side of pile Sync (the `pile.quest` Worker in §2.2) is new code. Apache-2.0 like the app, or AGPL as
   Plausible, Bitwarden and Ente use, so a competitor running it as a service must publish their changes?

---

## 2. Two paths, and paid help

### 2.1 (a) Bring your own Cloudflare (free; today's design)

What the user pays: nothing at a journal's size. R2's free tier is 10 GB-month of storage, 1 million Class A and 10
million Class B requests a month, egress free ([R2 pricing](https://developers.cloudflare.com/r2/pricing/)). Sahil's
own measured use is 11–17% of the Class A allowance and under 1 GB of storage for years (`docs/research/sync-release.md`
§3.5). The free tier is per Cloudflare account, so other R2 use in the same account shares it.

What stands in the way for a non-technical person: a Cloudflare account; **turning R2 on, which asks for a card**
("You must purchase R2 before you can generate an API token", [R2 authentication](https://developers.cloudflare.com/r2/api/tokens/);
`docs/PLAN-roadmap.md:166`); Cloudflare's consent screen naming account-wide permissions (the plain-language
explanation is a separate piece of work); and, for now, sign-in accepting only a new or empty bucket. The card step
is the one that loses people `[INFERENCE]`: it reads like a bill, though nothing is charged at this size.

What Sahil earns from it: nothing directly.

### 2.2 (b) A hosted pile Sync, run by Sahil (paid)

The same sync, encryption and bucket layout. The difference: the bucket lives in **Sahil's** Cloudflare account and
the user signs in with an email address instead of a Cloudflare account.

#### Keeping each user's data apart

| | **A bucket per user** | **A folder (prefix) per user in one bucket** |
|---|---|---|
| Limit | 1,000,000 buckets per account ([R2 limits](https://developers.cloudflare.com/r2/platform/limits/)) | Unlimited objects per bucket (same page) |
| Device credentials | Temporary credentials bound to that one bucket | Temporary credentials bound to the bucket and `prefixes: ["u/<id>/"]` |
| History lock | pile's three rules on each bucket, exactly as today (`with_pile_locks`) | One rule per user per prefix: a bucket holds at most **1,000 lock rules** ([bucket locks](https://developers.cloudflare.com/r2/buckets/bucket-locks/)), so ~333 users at three rules each; or one rule for everyone, which can't be lifted for one person |
| Deleting one person's data | Remove that bucket's rules, empty it, delete it | Needs per-user rules (above); otherwise impossible while the lock stands |
| Usage per person | Per bucket `[INFERENCE: R2 analytics group by bucket]` | Must be counted by listing |
| pile code changes | Small: the client already speaks to any bucket | The bucket layout gains a prefix everywhere |

**Long-lived keys don't scale:** Cloudflare allows **500 account API tokens per account**
([API limits](https://developers.cloudflare.com/fundamentals/api/reference/limits/)), so "a token per device" as
today stops at a few hundred devices. Use **temporary credentials** instead: bound to exactly one bucket, optionally
to prefixes, and at most 7 days long (`ttlSeconds` up to 604,800,
[API](https://developers.cloudflare.com/api/resources/r2/subresources/temporary_credentials/methods/create/)).
Signed locally (a JWT signed with the parent key), they can also list exact S3 actions, e.g. no `DeleteObject`, and
need no Cloudflare API call ([temporary credentials](https://developers.cloudflare.com/r2/api/s3/temporary-credentials/)).
A small Worker on `pile.quest` holds the parent key and hands each signed-in device a credential for its own bucket.
The R2 REST API is limited to 1,200 requests per five minutes per account (R2 limits page), which signing locally
avoids entirely. pile's S3 library already accepts a session token (`rusty-s3` 0.10.2,
`Credentials::new_with_token`, in the local cargo registry).

Revoking the parent key cuts off every user at once (temporary credentials page). That works for an emergency and
is a single point of failure: keep it in the Worker's secrets, never in the app.

**Recommendation for isolation:** a bucket per user, credentials signed in the Worker, scoped to that bucket, a day
long, refreshed by the app. Devices get no `DeleteObject` except on `m/`, through a second, narrower credential
`[INFERENCE: two credentials per device; the API takes one action list per credential]`.

#### What it costs per user

R2 Standard storage: $0.015/GB-month; Class A $4.50/million; Class B $0.36/million; egress free; free tier per
account as above ([R2 pricing](https://developers.cloudflare.com/r2/pricing/)). Sync's polling is Class A: an idle
sync is 2 Class A, and a device syncing every 30 s for 8 hours is ~57,600 a month ($0.26) before anything is written
(`docs/research/sync-release.md` §3.2, §3.5). So **requests cost more than storage** for text.

| User | Storage | Class A / month | Class B / month | R2 cost / month | / year |
|---|---|---|---|---|---|
| Light text: 20 MB `[INFERENCE: usage]` | $0.0003 | 20k | 20k | $0.10 | $1.17 |
| Typical text: 20 MB, two devices, open most of the day `[INFERENCE]` | $0.0003 | 60k | 60k | $0.29 | $3.50 |
| Heavy text: Sahil-like (measured upper bound, sync-release §3.5) | $0.0003 | 166k | 170k | $0.81 | $9.70 |
| Typical + 1 GB images | $0.015 | 70k | 70k | $0.36 | $4.26 |
| Typical + 5 GB images | $0.075 | 80k | 80k | $0.46 | $5.57 |

Fixed costs: Workers Paid **$5/month** for the account (10 million requests included,
[Workers pricing](https://developers.cloudflare.com/workers/platform/pricing/)); the domain and Apple developer
account already exist (`docs/PLAN-roadmap.md:160-161`); email for sign-in links `[INFERENCE: free tiers cover early
volume]`. The account's free tier absorbs the first handful of users. Cutting polling (a push notice from a Durable
Object or the Worker instead of listing every 30 s) would cut the biggest line `[INFERENCE]`.

#### Payment fees and margin

| Fee | On $4 monthly | On $48 yearly | Source |
|---|---|---|---|
| Stripe, US cards: 2.9% + 30¢ | $0.42 (10.4%) | $1.69 (3.5%) | [Stripe pricing](https://stripe.com/us/pricing) |
| Stripe Managed Payments (Stripe as the seller of record: sales tax/VAT handled): +3.5% | $0.56 (13.9%) | $3.37 (7.0%) | [Managed Payments](https://stripe.com/us/managed-payments) |
| Paddle (seller of record): 5% + 50¢ | $0.70 (17.5%) | $2.90 (6.0%) | [Paddle pricing](https://www.paddle.com/pricing) |
| Apple in-app purchase, Small Business Program: 15% | $0.60 | $7.20 | [Small Business Program](https://developer.apple.com/app-store/small-business-program/) |

**Bill yearly**: the fixed 30–50¢ per charge eats a monthly $4. Margin after fees and R2 at **$48/year**
(Obsidian Sync Standard's yearly price):

| | Typical + 1 GB ($4.26/yr R2) | Heavy text ($9.70/yr R2) |
|---|---|---|
| Paddle ($45.10 net) | $40.84 (85%) | $35.40 (74%) |
| Apple 15% ($40.80 net) | $36.54 (76%) | $31.10 (65%) |
| At $36/year via Paddle ($33.70 net) | $29.44 (82%) | $24.00 (67%) |

The real cost is Sahil's time: support, outages, billing questions `[INFERENCE]`. At ~$35 net per user per year,
$2,000 a month takes ~690 paying users; $5,000 a month ~1,700.

One thing from this machine: Stripe's pricing page served **India** prices and "Request an invite" (fetched
2026-10-27). Stripe is invite-only for businesses in India ([Stripe support](https://support.stripe.com/questions/stripe-accounts-are-invite-only-in-india)).
If Sahil's business is in India, a seller-of-record service (Paddle, or a US entity) is the practical route
`[INFERENCE: where the business is registered is Sahil's to confirm]`.

#### What encryption makes possible

- **Sahil can't read notes, page names or which page changed**: contents are sealed on the device, names are keyed
  hashes (`docs/PLAN-sync.md:185`), and the key never leaves the user's devices (Keychain, `docs/PLAN-sync.md:575`).
  What he can see: the email, payment records, bucket size, number of objects, request times and IP addresses.
  Cloudflare sees the last four too.
- **It's also why Sahil can't help someone who lost the key.** Same sentence as every service in §1. Hosted makes the
  recovery kit **more** important: users who pay expect "you can get it back", and the honest answer is "only with
  your kit".
- **A leaked parent key or a Worker bug** exposes sealed bytes, not notes; the lock stops device credentials deleting
  history (they can't change bucket settings). Sahil, as the account owner, can still lift a lock: that's what makes
  account deletion possible (§5).

#### Accounts and billing: the pieces

1. **Sign-up / sign-in**: email and a one-time link or code, on `pile.quest`. Avoid Google or other social login on
   iOS: apps that use one must also offer a privacy-focused alternative (guideline 4.8, Sign in with Apple in
   practice, [App Review Guidelines](https://developer.apple.com/app-store/review/guidelines/)).
2. **Payment**: web checkout (Paddle, or Stripe if available to him) for the Mac, which ships outside the App Store
   and isn't bound by Apple's rules. On iOS, guideline 3.1.1: unlocking a subscription in the app "must use in-app
   purchase". 3.1.3(b) lets an app honour a subscription bought on the web "provided those items are also available as
   in-app purchases within the app". On the **US storefront** apps may also link out to a web purchase (3.1.1(a),
   3.1.3, after the 2025 Epic ruling, [TechCrunch](https://techcrunch.com/2025/05/02/apple-changes-us-app-store-rules-to-let-apps-redirect-users-to-their-own-websites-for-payments/)).
   So the simple, compliant version: the same yearly plan as a web purchase and as an iOS in-app purchase (15%), the
   Worker accepting either receipt.
3. **Account deletion in the app**: "If your app supports account creation, you must also offer account deletion
   within the app" (guideline 5.1.1(v), same page). That needs the lock to be liftable by Sahil (§5).
4. **Lapse policy**: what happens when a payment fails: read-only, then deletion after a stated grace period.
5. **A privacy policy and a data-processing agreement** with Cloudflare as sub-processor; for EU users an EU-
   jurisdiction bucket is possible ([data location](https://developers.cloudflare.com/r2/reference/data-location/)).

#### The smallest version that works

1. Recovery kit, and images and other files syncing (§3). Without them, a paid "pile Sync" sells a promise it can't keep.
2. A Worker on `pile.quest` with a small database (D1 or KV): email sign-in; Paddle/Stripe and App Store receipts
   become "paid until"; on first payment, create bucket `u-<random>` and apply pile's three lock rules (the existing
   `with_pile_locks` logic); sign and hand out one-day credentials for that bucket to signed-in devices.
3. In pile: **"Use pile Sync"** beside **Sign in with Cloudflare**. It opens the browser to sign in, receives a
   session, fetches credentials, then runs today's connect (test write, key made on the device). Adding a device works
   as today, the link carrying the key and a one-time sign-in instead of a Cloudflare token.
4. Account page on the web: plan, renewal, download your recovery kit again (from a device), delete account.
5. Deletion: lift the bucket's rules, empty it, delete it, within a stated time; same after the lapse grace period.

Not needed for the first version: shares (§4), a web reader, teams, storage tiers beyond one generous plan.

### 2.3 (c) Paid setup help or support for bring-your-own

What it is: a scheduled call (30–60 minutes) where Sahil helps the person make a Cloudflare account, turn on R2 (their
card, their account), sign in from pile, add the phone, print and store the recovery kit, and check that a page
written on the phone reaches the Mac. Optionally a yearly "supporter" tier with priority email.

- Price anchors: Obsidian Catalyst $25 once; Immich $25 per person; Logseq backers $5/month; Nabu Casa $65/year.
  A one-off call at **$49–99** and a supporter tier at **$25–50/year** are in that range `[INFERENCE]`.
- What it earns: little per hour, and it doesn't scale. What it gives: the exact places non-technical people get
  stuck, which is the spec for (b)'s sign-up `[INFERENCE]`.
- The person ends up owning everything: their account, their bucket, their kit. Nothing for Sahil to run, and no
  data of theirs in his hands.
- Today's blocker: sign-in accepts only a new or empty bucket and the lock is permanent, so a mistake during a call
  can't be undone without the dashboard (§5's "lift the lock" fixes this).

### 2.4 The three paths side by side

| | (a) Bring your own | (b) Hosted pile Sync | (c) Paid setup |
|---|---|---|---|
| User needs | A Cloudflare account and a card on file | An email address and a payment | An hour and a Cloudflare account |
| Sahil runs | Nothing | A Worker, billing, support, deletion | Calls |
| Income | None | ~$35–41 per user per year at $48 | $49–99 per call `[INFERENCE]` |
| Sahil can read notes | No | No | No |
| Lost key | Gone without the kit | Gone without the kit | Gone without the kit |
| Ready when | Now (minus backup claims) | After §3's prerequisites + the Worker | Now |

### 2.5 Recommendation, and what Sahil must decide

**Recommendation:** keep (a) as the free default. Offer (c) now, to a few people, as paid setup, and keep notes on
where they get stuck. Build (b) once the recovery kit and file sync exist: a bucket per user, credentials signed in a
`pile.quest` Worker, one plan billed yearly at around $48 with images included, sold on the web and as an iOS in-app
purchase.

**Sahil decides:**
1. Build (b) at all: an ongoing service with uptime, support and billing, run by one person.
2. The price and what it includes (suggested: $48/year, storage up to 10 GB, history kept while subscribed).
3. Where the business is registered, which settles Stripe or Paddle.
4. iOS: sell in the app as well (15%) or only accept subscriptions bought elsewhere (allowed only if the in-app
   purchase also exists, per 3.1.3(b); the US storefront may link out).
5. The grace period after a failed payment, and how soon after deletion the data is gone.

---

## 3. What the bucket should promise

### 3.1 One sentence each

Plain words for the screen that sets sync up. "Today" is what's true now; "after" is what becomes true once §3.2 is done.

| Promise | (a) Your own Cloudflare | (b) pile Sync, hosted | (c) Set up with Sahil |
|---|---|---|---|
| **Devices** | Your pages show up on every device you add, even ones you wrote on offline. | Same; you don't need a Cloudflare account. | Same as (a), and Sahil checks it works with you. |
| **Backup**, today | Your bucket has a locked, encrypted copy of your writing, but not your pictures, and only your devices can read it: lose them all and it can't be opened. | Not offered until §3.2 is done. | Same as (a). |
| **Backup**, after | If you lose every device, your recovery kit and your bucket bring back every page and file. | If you lose every device, your recovery kit brings back every page and file; without the kit, nobody can, not even us. | Same as (a); you leave the call with your kit printed. |
| **History** | Every change that reaches the bucket is kept; nothing pile or a lost device does can erase it, only you can, from your Cloudflare account. | Every change is kept while you subscribe; when you delete your account or stop paying, it's deleted after [N] days. | Same as (a). |
| **Storage relief** | pile doesn't free space: each device keeps the whole pile. | Same. | Same. |

The history line in (a) is only true once the user has a way to lift the lock in pile (§5); today it's true
through the Cloudflare dashboard only.

### 3.2 What must exist before the word "backup"

| # | Prerequisite | Why | Today |
|---|---|---|---|
| 1 | **A recovery kit**: the encryption key plus where the bucket is, printed or saved at setup and checked once | The key lives only in each device's Keychain and isn't carried by backups (`docs/PLAN-sync.md:575-576`): lose every device and "the bucket can't be read" (`docs/PLAN-sync.md:529-530`) | Not built (being designed separately) |
| 2 | **Images and other files in the bucket** | Sahil's pile has 16.5 MB of attachments that don't sync (`docs/research/sync-release.md` §4.1, §4.4; `docs/PLAN-sync.md:530`) | Not built |
| 3 | **Restore from the kit alone, and a test that does it**: wipe every device, start a new one from the kit, compare | A new device already builds its pages from another device's history (`sync-release.md` §4.5), but only after joining with a link from a device you still have | Joining works; restoring from a kit doesn't exist |
| 4 | **Pages changed in other apps reach the bucket** | A page changed outside pile (Obsidian, Files) and not opened again in pile doesn't travel (`sync-release.md` §4.4; watcher planned, `docs/PLAN-sync.md:158-171`). Obsidian users, the people most likely to import, are the ones this bites | Not built |
| 5 | Whole-pile point-in-time restore ("my pile as it was on 3 March") | Expected of a backup `[INFERENCE]`. Page history and restore exist per page (⌘⇧H, `docs/PLAN-roadmap.md:106-107`); whole-pile snapshots exist only to a folder (`crates/pile-core/src/backup.rs:1-12`), not from the bucket | Nice to have; per-page history covers most needs |
| 6 | Thread places (`.pile/threads`) | Part of the pile (`docs/PLAN-sync.md:531`) | Not built; can be named as "not included" instead |

1–4 are required to say "backup"; 5 and 6 can be listed as "not included" in plain words.

### 3.3 Recommendation, and what Sahil must decide

**Recommendation:** until 1–4 exist, call it **sync** with **locked history**, never "backup", in Settings and on the
website. Put the recovery kit into setup (not optional) as soon as it exists. Never promise storage relief.

**Sahil decides:**
1. The exact words for the "Backup, today" sentence while 1–4 are missing, or leaving the word out entirely.
2. Whether to build 5 (whole-pile restore from the bucket) before a paid launch, or name it as missing.
3. For (b): how long history is kept after cancelling ([N] days above).

---

## 4. Shares: a note published as a web page

The plan already: render a note on the Mac into one static HTML page, "in its own public bucket on a `pile.quest`
subdomain under an unguessable path", unshared by deleting it (`docs/PLAN-roadmap.md:171-173`).

### 4.1 What R2 allows

- Public access is per bucket: a custom domain or the `r2.dev` test address
  ([public buckets](https://developers.cloudflare.com/r2/buckets/public-buckets/)). There's no "this folder public,
  that one private".
- `r2.dev` "is not intended for production usage and has a variable rate limit": throttled past "hundreds of
  requests/second" ([R2 limits](https://developers.cloudflare.com/r2/platform/limits/)).
- A custom domain "must have been added as a zone in the **same account** as the R2 bucket" (public buckets page).
  Most people with their own Cloudflare account have no domain there `[INFERENCE]`.
- Cloudflare's Workers static assets are free with unlimited requests
  ([billing](https://developers.cloudflare.com/workers/static-assets/billing-and-limitations/)) and come with a
  `workers.dev` address, but publishing one needs a permission to deploy Workers, another consent to explain.

### 4.2 Bring-your-own options, judged

| Option | Works for a non-technical person | Cost | Risk | Verdict |
|---|---|---|---|---|
| Make the sync bucket public | Yes | $0 | Every encrypted object becomes downloadable by anyone with a name, and anyone can run up reads on the user's bill | **No** |
| A second, public share bucket on `r2.dev` | Yes: one more bucket at sign-in | $0 at personal traffic | Cloudflare says not for production; rate-limited; ugly address | Acceptable for occasional personal links, labelled as such |
| A second bucket on the user's own domain | Only if they have a domain on Cloudflare | Domain ~$10/year `[INFERENCE]` | — | For the few who have one |
| Workers static assets in the user's account | Yes, but one more permission to explain | $0 | More consent scope | Later, if `r2.dev` proves too limited |
| Shares on `pile.quest`, run by Sahil, for everyone | Yes | Sahil pays (pennies, egress free) | Sahil hosts public content from people he doesn't know: abuse reports, takedowns | Free for (b) users; for (a) users only if Sahil wants to run it |

### 4.3 How the hosted path changes it

With (b), shares are simple: one public bucket in Sahil's account on `share.pile.quest` (the zone is already on
Cloudflare, `docs/PLAN-roadmap.md:160`), a folder per user, an unguessable path per page, **no lock** (unsharing has to
delete), `noindex` by default. The Worker hands out a credential for that user's share folder only. Sahil then needs a
"report this page" link, a takedown routine and terms that say what isn't allowed `[INFERENCE: standard for any
public host]`.

A shared page is public by design: not end-to-end encrypted. A "private link" variant (the key in the part of the URL
after `#`, which browsers don't send to the server) would need JavaScript in the page, which the plan rules out
(`docs/PLAN-roadmap.md:171`); it's an option, not a recommendation.

### 4.4 Recommendation, and what Sahil must decide

**Recommendation:** shares never touch the sync bucket. For (b), shares on `share.pile.quest` are part of the plan.
For (a), start with a separate share bucket on `r2.dev`, made only when the user first shares something (not at
sign-in), with a plain note that it's a basic address, and an option to connect their own domain.

**Sahil decides:**
1. Whether bring-your-own users may publish on `pile.quest` (free, or as a reason to pay), knowing he then answers
   for what's published there.
2. Shares as part of the paid plan or free for everyone.

---

## 5. The indefinite lock

### 5.1 What's locked today

| Prefix | Holds | Locked | Who deletes |
|---|---|---|---|
| `c/` | Each device's history chunks | Indefinitely | Nobody, while the rule stands |
| `o/` | Snapshots | Indefinitely | Nobody, while the rule stands |
| `j/` | Which device took which link, and removals | Indefinitely | Nobody, while the rule stands |
| `m/` | Manifests (what each device has published) | No | Each device deletes its own beyond the newest ten (`lib.rs:340`, `1308-1310`); a leaked device key could delete any |

Sources: `cloudflare.rs:918-943`, `1116-1120`; `docs/PLAN-sync.md:176-180`, `423-427`.

### 5.2 What Cloudflare offers ([bucket locks](https://developers.cloudflare.com/r2/buckets/bucket-locks/))

- A rule covers a prefix and either an **age** ("for a specific duration. For example, 90 days", `maxAgeSeconds`), a
  **date** ("until January 1, 2026"), or **indefinitely**. Up to 1,000 rules per bucket; where rules overlap, "the
  strictest (longest) retention requirement takes precedence".
- A lock blocks "overwrites, deletes, completing uploads that started earlier, and removal by lifecycle rules"; it
  doesn't stop new objects.
- "A bucket cannot be emptied while any bucket lock rules are configured."
- **Rules can be removed**, in the dashboard, with Wrangler or through the API, by anyone allowed to "edit R2 bucket
  configuration" (same page). "Indefinite" means *until the account owner removes the rule*, not forever. The keys
  pile gives devices (*Bucket Item Write*) can't change rules (`docs/PLAN-sync.md:462`, `583`).

### 5.3 What a time limit would actually protect

An age rule protects each object for N days **from when it was written** `[INFERENCE: how `maxAgeSeconds` reads; S3
Object Lock works the same way]`. pile's history is mostly old objects: everything from last year is what rebuilds
the pages. Under a 90-day rule, anyone holding a leaked device key could delete every chunk older than 90 days at once.
Only the last 90 days of writing stays guarded. The lock exists precisely because device keys can delete (R2 has no
write-without-delete permission, `docs/PLAN-sync.md:583`). So:

- **Indefinite** guards the whole history against leaked keys and pile's own bugs. Cost: deleting needs the owner to
  lift the rule first.
- **Age (30/90/365 days)** guards only recent writing; old history becomes deletable by any device key. It doesn't
  make deletion "automatic" either: pile never deletes `c/` or `o/`, so a separate clean-up step would still be needed
  (`docs/PLAN-sync.md:190`).
- **Date** is an age rule that you have to keep moving forward.

### 5.4 What an indefinite lock costs over time

Text grows ~0.2 GB a year at Sahil's rate (`docs/research/sync-release.md` §3.1): 10 GB of free tier lasts decades.
Images are written once by content, so replaced or deleted pictures stay. With 5 GB of pictures and some added and
removed each year `[INFERENCE: churn]`, at $0.015/GB-month:

| Pictures added and later removed per year | After 1 year | After 5 years | After 10 years |
|---|---|---|---|
| 0.5 GB | 5.5 GB: $0.08/month | 7.5 GB: $0.11/month | 10 GB: $0.15/month |
| 1 GB | 6 GB: $0.09/month | 10 GB: $0.15/month | 15 GB: $0.23/month |
| 2 GB | 7 GB: $0.11/month | 15 GB: $0.23/month | 25 GB: $0.38/month |

On (a) the first 10 GB is free, then cents a month. On (b) it's a cost per user that never ends while the lock stands,
which is why hosted deletion must lift it. Money isn't the problem with an indefinite lock; deleting is.

### 5.5 Deletion expectations

- **A user deleting a page.** Today a delete doesn't even reach the other devices (`docs/PLAN-sync.md:530-531`). When
  it does, people will expect "deleted" to mean gone. With an indefinite lock, the page's past edits stay in the
  bucket, sealed. Two honest answers: say so ("deleted pages stay in your locked history until you clear it"), or
  offer a deliberate "remove for good", which lifts the lock, rewrites history without that page and locks again
  (`docs/PLAN-sync.md:190`). A third, later design: a key per page kept only in manifests (which aren't locked), so
  forgetting the key makes the locked chunks unreadable (crypto-shredding) `[INFERENCE: format change, not designed]`.
- **GDPR, bring-your-own.** The bucket is the user's, in their own Cloudflare account; Sahil never holds the data.
  A person's own journal is "a purely personal or household activity", outside the GDPR (Art. 2(2)(c),
  [GDPR](https://eur-lex.europa.eu/eli/reg/2016/679/oj)). The user can always lift the lock themselves; pile should
  make that one button, not a dashboard hunt.
- **GDPR, hosted.** Sahil holds accounts (email, payments: personal data without question) and sealed buckets.
  Article 17 gives a right to erasure "without undue delay" (same regulation). The UK regulator accepts that backups
  can't always be wiped at once but says data must be put "beyond use" and people told plainly what happens
  ([ICO](https://ico.org.uk/for-organisations/uk-gdpr-guidance-and-resources/individual-rights/individual-rights/right-to-erasure/)).
  Encrypted data whose key Sahil never had may not even count as personal data in his hands: the EU Court of Justice
  held that pseudonymised data isn't personal data "in all cases and for every person" (*EDPS v SRB*, C-413/23 P,
  2025-09-04, [judgment](https://eur-lex.europa.eu/legal-content/EN/TXT/HTML/?uri=CELEX:62023CJ0413))
  `[INFERENCE: how it applies to pile is a lawyer's question]`. Either way, deleting the whole bucket on request
  (lift the rules, empty, delete) settles it, and Apple requires in-app account deletion anyway (§2.2).
- **The Settings sentence** "nothing pile wrote there can be removed or replaced" (`settings_page.rs:852`) is too
  strong: manifests can be removed by any device key, and the owner can lift the lock. Suggested: "Your history in
  this bucket is locked: pile and your devices can't remove it. Only you can, from Cloudflare."

### 5.6 Recommendation, and what Sahil must decide

**Recommendation:**
1. **Keep the indefinite lock on `c/`, `o/` and `j/`** in both paths. A time limit protects only the newest writing,
   and history is the point.
2. **Add "Remove pile's lock…"** to Settings, behind the same Cloudflare consent as signing in (the sign-in scope
   `workers-r2.write` already covers bucket settings, `docs/PLAN-sync.md:430`), with plain words: what it allows, that
   a leaked key could then delete history, and that pile puts it back when the clean-up is done. That makes
   bring-your-own deletion, starting over, and a set-up call gone wrong all fixable without the dashboard.
3. **Hosted:** the same three rules on every user's bucket; Sahil's Worker lifts them only to delete an account or
   after the lapse grace period, and logs it. Device credentials there have no `DeleteObject` except on `m/`.
4. **Manifests:** consider a short age rule on `m/` (e.g. 7 days) so a leaked key can't erase the latest manifests,
   once pruning skips the young ones `[INFERENCE: code change in pruning]`.
5. Fix the Settings sentence (§5.5).

**Sahil decides:**
1. Indefinite, as recommended, or a time limit with its gap understood (§5.3).
2. Whether "remove for good" for a single page is a feature, and when.
3. For hosted: the deletion timeline promised in the privacy policy (e.g. account deletion completed within 30 days).

---

## 6. All of Sahil's decisions in one place

1. Income model: hosted service, paid setup, supporter payments, or a mix (§1.3).
2. No paid-only features in the app? (§1.3)
3. Licence for the hosted server code: Apache-2.0 or AGPL (§1.3).
4. Build hosted pile Sync at all; price and inclusions; billing country and processor; iOS in-app purchase; lapse
   grace period (§2.5).
5. Offer paid setup calls now, and at what price (§2.3, §2.5).
6. Words for "backup" while its prerequisites are missing; whole-pile restore before a paid launch; history kept after
   cancelling (§3.3).
7. Shares for bring-your-own users on `pile.quest` or not; shares free or paid (§4.4).
8. Lock duration; "remove for good" for a page; hosted deletion timeline (§5.6).
