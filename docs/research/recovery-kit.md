# Recovery kit: getting your pile back when every device is gone

Status: **built 2026-10-27** as recommended, with Sahil's decisions: (1) A, the existing key as 24 BIP39 words; (2)
G2, the kit as the last step of signing in and a red "Recovery kit · Not saved" row until three words are typed
back; (3) the printable HTML page, no PDF crate, the iPhone showing the words only; (4) iCloud Keychain not now.
What was built and its tests: `PLAN-sync.md` "Recovery kit". Researched the same day; it answered
`PLAN-sync.md`'s "Not yet: a recovery phrase for the key" and `docs/research/sync-release.md:634-635` (question 16).

## The decision in one paragraph

**Recommended:** the recovery kit holds **the pile's existing 32-byte key written as 24 words** (the BIP39 English
word list, MIT-licensed) and **the place of the bucket** (Cloudflare account ID and bucket name, or the endpoint and
bucket for another S3 provider). It never holds a device's bucket token. pile shows the kit **as the last step of
signing in with Cloudflare** and asks you to type back three of the words. You may put that off once, but until you
do, Settings shows a red line: "Not saved: if you lose this Mac, the copy in your bucket can't be opened." The kit is
saved as a **one-page HTML file** you print from the browser. It has no QR code. To recover, use **Recover with your
recovery words…** in Settings → Sync: type the words, sign in with Cloudflare, pick the bucket the kit names, and
pile checks that the words open it. pile then makes this device a new token and brings the pile back from the
bucket's history. A bucket entered by hand works the same way through **Another S3 bucket…**, which asks for the words
when the bucket already holds a pile. A device that joins by link never needs the kit, and any device that holds the
key can show the words. **iCloud Keychain is judged as a later, opt-in extra, not the kit.** Because the words are
the key pile already uses, Sahil's Mac and iPhone get a kit for the pile they already sync. Nothing is encrypted
again and the bucket format doesn't change.

What the kit promises, in one sentence a user can follow: *"The words alone can't reach your bucket, and your
Cloudflare login alone can't read your notes. With both, you can get everything back on a new device."*

---

## 1. What pile has today

| Fact | Where |
|---|---|
| One 32-byte master key per connection. BLAKE3 derives two keys from it: one names objects, one seals them (XChaCha20-Poly1305) | `crates/pile-sync/src/crypto.rs:4-7, 23-30` |
| The master key is 32 random bytes from `getrandom`. No password is involved and nothing is derived from the person | `crypto.rs:32-38` |
| A new key is made whenever a connection is made, by hand or by signing in (`Session::mint` calls `Connection::s3`) | `crates/pile-sync/src/connection.rs:194`; `crates/pile-sync/src/cloudflare.rs:613-620` |
| The key is kept as hex in the `Connection`, which lives in the Keychain (`quest.pile.sync`). It is never in the pile | `connection.rs:1-5, 29-30, 110, 355-364` |
| On the iPhone the Keychain item is `AfterFirstUnlockThisDeviceOnly`, so it never moves through a backup or a restore | `connection.rs:797-801, 845` |
| On the Mac it is a file-based login-keychain item (`set_generic_password`), which iCloud Keychain does not sync | `connection.rs:791-795` |
| A link is the whole connection (endpoint, bucket, token, **master key**) as hex, without the devices it added | `connection.rs:269-279` |
| `pile sync link` refuses a connection that has a token Cloudflare minted, because printing the link would hand that device's token out | `crates/pile/src/sync.rs:649-661` |
| Signing in takes a new bucket or an existing **empty** one. A bucket holding `m/` is refused as `BucketInUse`, and anything else as `BucketNotEmpty`. The token made for it is then removed again | `cloudflare.rs:6, 128-132, 199-208, 626-634, 582-588` |
| Each device gets its own token. The OAuth token is revoked as soon as the bucket is made, and no refresh token is kept | `cloudflare.rs:7-24`; `crates/pile/src/settings_page.rs` `make_bucket` (≈ line 811) |
| `c/`, `o/` and `j/` are locked indefinitely, so nothing pile uploaded can be deleted | `cloudflare.rs:918-922, 1116-1120` |
| Manifests are named `m/<keyed hash of "w/<writer>">/<seq>`. Each one is sealed under its own name, so a wrong key can't open it or even tell which writer it belongs to | `crates/pile-sync/src/lib.rs:413-415, 649, 2020-2024` |
| A new device with an empty pile pulls every other writer's newest manifest and its chunks. That is how the phone gets the Mac's pile today | `lib.rs:1343-1376`; `PLAN-sync.md:406-410` |
| The Devices list reads the `j/` notes. A device whose own token Cloudflare minted can remove any other device's token | `crates/pile-sync/src/devices.rs:23-25, 88-103` |
| Settings → Sync offers three ways in: Sign in with Cloudflare, Join from another device, Another S3 bucket… | `settings_page.rs` `Way` (≈ line 155), `way_in` (≈ line 2268) |
| Connecting by hand only checks that the bucket can do what pile needs. It **does not look for a pile already in the bucket**, so a second key can end up writing into a bucket that already holds a pile `[INFERENCE from connection.rs:241-245 and settings_page.rs connect: no listing of m/]` | `connection.rs:241-245, 583-650` |
| Sync doesn't yet carry images, other files or threads | `PLAN-sync.md:529-533` |
| Folder snapshots are plain, unencrypted copies of every file in the pile (images included), with no key | `crates/pile-core/src/backup.rs:1-21` |
| The Mac app is signed ad hoc or with an Apple Development identity and has **no entitlements and no provisioning profile** | `scripts/bundle.sh:46-49` |

**What happens today when every device is lost.** The bucket still holds every chunk and snapshot, because they're
locked. Without the master key, though, nothing in it opens and its object names say nothing. The Cloudflare account
still works, but signing in refuses the bucket (`BucketInUse`), and no device is left to make a link. The only other
copy is a folder snapshot, if one was set up (`backup.rs`). Also, **losing only the Mac is already a dead end when the
iPhone survives.** The iPhone holds the key, but it can't add a device ("Add or remove a device on your Mac",
`settings_page.rs` `ADD_ON_MAC`). A new Mac's sign-in refuses the bucket, and `pile sync link` refuses a token
Cloudflare minted. The kit fixes this case too, because the iPhone can show the words.

## 2. How others do it, and what people actually lose

| Product | What you keep | Form | When it's asked for | What's lost without it |
|---|---|---|---|---|
| **1Password** | Secret Key (34 characters, 128 bits) plus your account password, sign-in address and email | **Emergency Kit PDF**, with a blank to write the password in and a QR Setup Code | "1Password asks you to save your Emergency Kit when you create an account" | "No one can access your 1Password data without your Secret Key. That includes **you**." Copies of the Secret Key are also kept in device backups and in iCloud Keychain ([Emergency Kit](https://support.1password.com/emergency-kit/), [Secret Key](https://support.1password.com/secret-key-security/)) |
| **Bitwarden** | Master password, and optionally Emergency Access (a trusted person) | Nothing printed (there's an optional "security readiness kit") | — | "There is no way for Bitwarden to recover the account or its data", so you delete the account and start over ([Forgot master password](https://bitwarden.com/help/forgot-master-password/)) |
| **Standard Notes** | Account password | — | — | "Password resets are simply not possible." Your only way out is exporting from a device that's still signed in ([help](https://standardnotes.com/help/6/i-ve-forgotten-my-password-what-should-i-do)) |
| **Obsidian Sync** | An encryption password you choose for each vault | Something you remember | When the vault is made ("can't be changed later") | "If you forget or lose your custom encryption password, your data remains encrypted and unusable forever" (quoted from the help page in [this forum thread](https://forum.obsidian.md/t/how-to-reset-vault-encryption-password/44650), which had 19,640 views) |
| **Apple ADP** | Device passcode, a **recovery contact** or a **28-character recovery key** | Code or person | **Before ADP can be turned on**: "you're guided to set up at least one alternative recovery method" | "Apple doesn't have the encryption keys needed to help you recover" ([ADP](https://support.apple.com/en-us/108756), [data security](https://support.apple.com/en-us/102651)) |
| **Ente** | **24-word recovery key** | Words, downloadable as `ente-recovery-key.txt` | At sign-up: "immediately save your recovery key before uploading any photos" | Without it, with the password lost and every device logged out, data is lost "permanently". Ente warns against an unencrypted file on your computer, emailing it to yourself, a screenshot, or keeping only one copy ([FAQ](https://ente.io/help/photos/faq/security-and-privacy)) |
| **Proton** | **12-word recovery phrase** (simplified BIP39) that unlocks a backup copy of the account key; or a recovery file | Recovery Kit PDF | At sign-up | Resetting by email or SMS gets the account back **but not the data**: "Your emails, files, and calendars will appear encrypted". Proton also says not to keep the phrase in Proton Drive or Pass: "You won't be able to access any Proton services if you get locked out" ([recovery phrase](https://proton.me/support/recovery-phrase), [engineering post](https://proton.me/blog/data-recovery-end-to-end-encryption)) |
| **BIP39** | 128–256 bits of randomness plus a checksum of `ENT/32` bits from SHA-256, written as 11-bit words. **256 bits gives 24 words.** The first four letters identify each word | 2,048-word list | — | **License: MIT** ([BIP-0039](https://github.com/bitcoin/bips/blob/master/bip-0039.mediawiki), [english.txt](https://github.com/bitcoin/bips/blob/master/bip-0039/english.txt)) |

**What people actually lose, and why** (drawn from the sources above):

1. **They never saved it.** The prompt came while they were busy setting up, and "later" never happened. 1Password
   and Ente both put the kit at creation time for this reason. Apple won't turn ADP on until a recovery method exists.
2. **They saved it on the thing they lost.** Ente's own advice for finding a lost key is to search the Downloads
   folder, and its "do not" list (a file on the computer, a screenshot in Photos) describes the same mistake. A kit
   kept only in `~/Downloads` of the Mac that was stolen is no kit.
3. **They saved it inside the system it protects.** Proton tells users not to keep the phrase in Proton Drive. For
   pile, that means not keeping it only in a pile note: those notes are exactly what's gone.
4. **They got back in but not to their data.** Proton's email or SMS reset returns the account with the data still
   locked. The pile equivalent is getting your Cloudflare login back and finding a bucket of unreadable objects.
5. **They forgot a password they chose.** This is Obsidian's model, and the forum shows what happens. A remembered
   password is also weak, "about 40 bits of entropy on average" (1Password, Secret Key page).
6. **They mixed up the kinds of code.** Ente has to explain that its recovery key "is different from verification
   codes", and 1Password that the Secret Key "is not a backup code". pile already has a link, a token and a
   Cloudflare password, so the kit's words need a name that is plainly none of those.
7. **A photo of the words leaked.** The SparkCat trojan, found in App Store and Google Play apps, read photo galleries
   with OCR looking for wallet recovery phrases ([Kaspersky, 2025](https://www.kaspersky.com/blog/ios-android-ocr-stealer-sparkcat/52980)).
   24 BIP39 words are exactly what such tools look for. For pile, the words alone don't reach the bucket (someone
   would also need the Cloudflare account), but "don't screenshot it" still belongs on the kit.

On the scale of the problem: when people hold keys themselves, a lot gets lost. Chainalysis estimated that about 20%
of all bitcoin, around 3.7 million, sits in lost or stranded wallets, mostly from lost keys
([NYT, 2021](https://www.nytimes.com/2021/01/13/business/tens-of-billions-worth-of-bitcoin-have-been-locked-by-people-who-forgot-their-key.html)).

## 3. Options, judged

### 3.1 What the words are

| | Option | For | Against | Verdict |
|---|---|---|---|---|
| A | **24 BIP39 words that encode the existing 32-byte master key directly** (the 256 bits are the key; BIP39's PBKDF2 seed step isn't used) | No format change. Existing piles (Sahil's) get a kit for the key they already use. The checksum catches 255 in 256 single-word mistakes offline [arithmetic: 8 checksum bits]. Four-letter prefixes are enough to type. Same length as Ente | 24 words to write by hand | **Recommended** |
| B | 12 words (128 bits) that unlock a copy of the master key stored in the bucket (Proton's design) | Half the writing; 128 bits is still out of reach (1Password's Secret Key is 128 bits) | A new object kind in the bucket, which must be locked and must survive, and a second layer to get right. A key that leaked stays leaked whatever the words are, so "change your phrase" buys nothing | Not now; possible later to make the kit shorter |
| C | The key as 64 hex or 52 base32 characters (like Apple's 28-character recovery key, which has less entropy) | No word list | Error-prone to copy by hand; a typo can't be pointed at ("character 37 is wrong") | No |
| D | A password you choose, stretched with Argon2 (Obsidian's model) | Nothing to print | It gets forgotten (§2.5), it's weak against anyone with the bucket's bytes, and it needs a KDF and a key-wrapping format | No |
| E | Only iCloud Keychain, with no words | Nothing to do | Apple only. It goes when the Apple account goes, the Mac needs a provisioning profile (§3.3), and a bucket entered by hand on another platform gets nothing | No, as the kit. Yes later, as an extra (§3.3) |
| F | A recovery contact or split shares (Apple, Ente Legacy, Bitwarden Emergency Access) | Nothing to lose on paper | Needs a server or the other person's device. pile has no accounts and runs no service (`PLAN-roadmap.md:57`, `sync-release.md` row 7) | No. The kit tells you to give a copy to someone you trust, as 1Password's does: the paper version of a recovery contact |

### 3.2 When the kit is shown

| | Option | For | Against | Verdict |
|---|---|---|---|---|
| G1 | **Hard gate**: no sync until the kit is checked (Apple ADP) | Nobody syncs without a kit | Syncing without a kit is never *worse* than not syncing: the device keeps its copy either way. A gate adds no safety, only friction, and the sign-in's undo states get harder to get right | No |
| G2 | **Last step of signing in, then a red line in Settings until three words are typed back** | Can't be missed. Matches 1Password and Ente at creation. The danger (believing the bucket is a backup when it isn't one yet) is stated in plain words until it's fixed | Someone can ignore a red line | **Recommended** |
| G3 | Only in Settings, for whoever looks | Simple | Failure 1 in §2 | No |

Typing back three words chosen at random (for example word 4, word 11 and word 19) is the proof. A "Save" button only
proves a file landed in Downloads (§2.2).

### 3.3 iCloud Keychain as well?

1Password keeps copies of its Secret Key in iCloud Keychain, so a lost device can be restored "with just your account
password" ([Secret Key](https://support.1password.com/secret-key-security/)). iCloud Keychain is end-to-end encrypted
even without ADP ([Apple](https://support.apple.com/en-us/102651)). It can be brought back on a new device with the
Apple Account, an SMS code and the iCloud security code or device passcode, checked by HSMs that destroy the record
after 10 failed tries ([escrow](https://support.apple.com/guide/security/escrow-security-for-icloud-keychain-sec3e341e75d/web)).

Against using it now:

- On macOS a synced item needs the data protection keychain. Its access groups come from entitlements that "must be
  authorized by a provisioning profile" ([TN3137](https://developer.apple.com/documentation/technotes/tn3137-on-mac-keychains)).
  pile's Mac bundle has none (`scripts/bundle.sh:46-49`), and the `pile` command line can't have one.
- A synced item can't be `…ThisDeviceOnly` ([kSecAttrSynchronizable](https://developer.apple.com/documentation/security/ksecattrsynchronizable)).
  pile chose `ThisDeviceOnly` on purpose for the connection (`connection.rs:797-801`).
- If the Apple Account is lost, the key goes with it, so it can't replace the paper.

**Verdict: later, opt-in, key only.** Once the Mac app ships with Developer ID and a profile (`sync-release.md` §1),
Settings gets a switch: *"Also keep the recovery words in iCloud Keychain"*. This would be a separate synchronizable
item (service `quest.pile.recovery`) holding only the master key, never the token, and the recovery screen would
offer it when it's there. The paper kit stays required either way.

### 3.4 What goes in the kit besides the words

- **Yes: where the bucket is.** On R2: the Cloudflare **account ID** (`Minted::account`, `connection.rs:62-67`) and
  the **bucket name**. Elsewhere: the endpoint, region and bucket. For a folder: its path. Recovery needs to know
  where to look, and none of these is a secret.
- **Yes: blanks to fill in by hand**: "Cloudflare login email: ____" and "Other copy kept at: ____".
- **No: the device's bucket token.** Recovery signs in and makes a new token. A token on paper would be a standing
  credential that the Devices list can't name, and it would stop working anyway once that device is removed.
- **No: the Cloudflare password or 2FA codes.** The kit says so: *"Don't write your Cloudflare password on this
  page."* Keeping the two apart is what makes the one-sentence promise true.
- **No QR code.** pile has no camera flow for one: the iPhone can't sign in with Cloudflare (`PLAN-sync.md:442-445`),
  and the Mac has no scanner. A QR also makes the key readable by machine from any photo of the page (§2.7), and it
  would add a dependency. 1Password's QR is a sign-in shortcut, which pile's device links already cover.

### 3.5 Form of the saved kit

| Form | For | Against | Verdict |
|---|---|---|---|
| **One self-contained HTML page** (no script, no network, print styles), saved through the Mac's Save panel (the vendored GPUI implements `prompt_for_new_path`: `vendor/gpui-pre-macos/src/platform.rs:946`) and opened in the browser to print or "Save as PDF" | Lays out a numbered word grid and instructions. No new crate. Printable and keepable | Printing takes one step in the browser | **Recommended** |
| A PDF made by pile | One file type everyone knows | No PDF crate in the workspace (`Cargo.lock`). `printpdf` would add compile time and disk, which is tight | No |
| Plain text (Ente's `.txt`) | Simplest | No layout. Reads like "a file on your computer", which is exactly what Ente warns against | No |

On the iPhone: **show the words only.** No Copy button, because the clipboard reaches the Mac through Universal
Clipboard and is readable by other apps `[INFERENCE]`. No file either: signing in happens on a Mac, so the kit is
made there.

### 3.6 Remembering that the kit was saved

The connection gets `kit: Option<Kit { saved: date, device }>`. It is kept in the Keychain **and carried in links**,
so a device that joins after the kit was saved doesn't nag. The red line shows only on a Mac whose connection has no
`kit`. The iPhone always offers "Show words" and never nags. Judged against a sealed write-once note in the bucket
(`j/<keyed hash of "j/kit">`), which every device would learn from: that is cleaner when two Macs joined before the
kit was saved, but it costs a GET whenever Settings opens and adds a note kind. That case is rare, so it's not worth
it now.

## 4. The design

### 4.1 First sign-in (Mac)

Sign in with Cloudflare → account → **New bucket** → Connect (as today) → **Save your recovery kit** (words, Save
Recovery Kit…, I wrote them down) → **Check your kit** (three words) → done. Sync starts at Connect, as today
(`sync::connect`), and the kit step comes after it. "Remind me later" leaves the red line in place. If the sign-in
fails, there's no kit to show, and `Session::undo` behaves as today.

### 4.2 Existing connections (Sahil's Mac and iPhone)

When pile updates, the Mac's Sync section shows the **Recovery kit** row in red: "Not saved". Save Recovery Kit…
gives the words for the key already in use. Nothing in the bucket changes.

### 4.3 Recovering on a new Mac after every device is lost

1. Settings → Sync → **Recover with your recovery words…** (a fourth quiet link under the sign-in button).
2. Type the 24 words. They're checked offline: number of words, each word, checksum. An unknown word is named by its
   position, with the closest word from the list as a suggestion.
3. **Sign in with Cloudflare** (the same consent as today). The bucket list leaves out "New bucket" and puts `pile-…`
   buckets first. The note says "Pick the bucket your kit names."
4. **Recover**: `Session::recover` mints a token for this Mac on that bucket, lists it, requires a pile there (`m/`),
   and opens the newest manifest or a `j/` note with the key. Only if that works does it add pile's locks to the
   bucket (they're already there, so nothing changes) and return the connection, with `kit` set because the words
   were just typed. Wrong words, or no pile in the bucket: the token is removed (`Undo` with `created: false`, so the
   bucket is never deleted) and the screen says which of the two it was.
5. `sync::connect(…, Joining::Own)` keeps the connection, writes this Mac's claim and syncs. The new writer pulls
   every lost device's manifests, and the pages come back on disk (`lib.rs:1343-1376`).
6. The note points to **Devices**, where the lost Mac and iPhone appear with their own keys and **Remove**. This works
   because the recovered connection is minted, so it knows the account (`devices.rs:88-90`).

### 4.4 Other ways in

- **Signing in normally to a bucket that holds a pile** (someone who skipped "Recover"): still refused, but
  `BucketInUse` now points to the way that works: Recover with your recovery words…, or Add a device on a device that
  still syncs.
- **iPhone only, Mac lost**: the phone can't sign in with Cloudflare. "Recover with your recovery words…" on the
  phone leads to **Another S3 bucket…** (R2 preset) with a token made in Cloudflare's dashboard. The kit's account ID
  fills in the endpoint.
- **Another S3 bucket… / `pile sync connect`**: Connect now lists `m/` first. If there's a pile and no words were
  given, it stops and asks for them (it doesn't write a second key into a pile's bucket, which today goes
  unnoticed). With words, it uses that key and checks that it opens the pile, as in step 4. The kit for these
  buckets names the endpoint, region and bucket, and tells you to make a new access key in the provider's dashboard.
- **Joining by link**: the link carries the key, so no words are needed. The joined device can show the words
  afterwards.
- **Keychain lost, Mac kept** (Keychain reset, Disconnect, or a fresh macOS user): the same Recover flow. The pile
  folder keeps its writer id, and the bucket's newest manifest rebuilds what this device had published
  (`sync-release.md:341`).
- **Mac restored from Time Machine**: the login keychain may come back with the key
  `[INFERENCE; TN3137 notes macOS 26.4 keychains can depend on a protected entropy file outside the backup]`. The
  kit doesn't depend on this.

### 4.5 What recovery brings back, said plainly

Your notes and their history: every page that synced. **Not** images, other files or threads, which sync doesn't
carry yet (`PLAN-sync.md:529-533`). Folder snapshots carry those and need no key (`backup.rs`). The recovery screen
and the kit both say so. When sync starts carrying files, that sentence goes. **Done (2026-10-31):** sync carries files
(`PLAN-sync.md` "Files"); the screen and the kit now say pictures and other files come back too.

### 4.6 What the kit can't do

- **It can't make a stolen key safe.** If a lost device was stolen, its copy of the key still opens what's in the
  bucket. Recovery brings the pile back, but protecting what you write next takes a new bucket and key, which is
  today's advice (`settings_page.rs` remove note, ≈ line 1416). Rotating keys is a separate piece of work.
- **It can't help without the Cloudflare account.** If the account is lost, the bucket is unreachable. The kit says:
  keep your Cloudflare login working, including its 2FA backup codes.

### 4.7 Paid help (for the offering being designed)

The kit fits a hand-held setup without anyone else seeing the words. The person prints or writes the kit on their own
Mac, and the helper never sees the words. pile never sends them anywhere, so a helper (or pile's author) can't
recover a pile for someone, and the kit has to say so: *"Nobody can recover these words for you, including whoever
helped you set up pile."*

## 5. Wording, screen by screen

These follow the tone of the current Sync line ("encrypted on this Mac before they leave it… Cloudflare stores them
but can't read them", `settings_page.rs` `SYNC_LINE_MAC`). Words in **bold** are buttons.

**Ways in (not syncing yet).** As today, plus a fourth quiet link:
> or Join from another device · Another S3 bucket… · Recover with your recovery words…

**Save your recovery kit** (Mac, right after Connect succeeds):
> **Save your recovery kit**
> Your notes are locked with a key that only your devices have. If you ever lose all of them, these 24 words are the
> only way to open the copy in your bucket. Nobody else has them: not Cloudflare, not pile.
>
> 1 legal · 2 winner · 3 thank · … · 24 title
>
> Print it or write the words on paper, and keep it with your important papers. Don't keep it only on this Mac, and
> don't take a screenshot.
>
> **Save Recovery Kit…** · **I wrote them down** · Remind me later

**Check your kit:**
> Check your kit: type word 4, word 11 and word 19.
> [4 ____] [11 ____] [19 ____] **Check**

- Wrong: "Word 11 isn't right. Look at your kit again."
- Right: "Your recovery kit is saved. pile won't ask again."

**Recovery kit row** (Sync section, under the bucket):

- Not saved (Mac, red): "**Recovery kit** · Not saved. If you lose this Mac, the copy in your bucket can't be
  opened." **Save Recovery Kit…**
- Saved (Mac): "**Recovery kit** · Saved 27 Oct 2026." **Show words**
- iPhone: "**Recovery kit** · The 24 words that open your bucket if you lose every device." **Show words**
- Show words asks first: "Show the recovery words? Anyone who sees them and can get into your Cloudflare account can
  read your notes." **Show** · Cancel. Then the grid, and **Hide**.

**Recover with your recovery words…**
> **Recover your pile**
> For when the devices that synced this pile are gone. Type the 24 words from your recovery kit, in order. The first
> four letters of each word are enough.
> [________________] **Continue** · Back

- Wrong count: "That's 23 words. Your kit has 24."
- Unknown word: "Word 7, "tabel", isn't one of the kit's words. Did you mean "table"?"
- Checksum: "These words don't fit together: one is probably wrong or out of order. Check them against your kit."
- Words fine (Mac): "Now sign in with the Cloudflare account that holds your bucket. Your kit names it."
  **Sign in with Cloudflare** · or Another S3 bucket…
- Words fine (iPhone): "Signing in with Cloudflare works on a Mac. On this iPhone, use Another S3 bucket… with a
  key for that bucket made in Cloudflare's dashboard (R2 → Manage API tokens)." **Another S3 bucket…**

**Choosing the bucket while recovering:**
> Signed in to Cloudflare. Which bucket holds your pile? Your kit names it (pile- and eight letters).
> [pile-k3f9abcd] [photos] **Recover** · Cancel

- Busy: "Checking that your words open pile-k3f9abcd…"
- Wrong words: "These words don't open the pile in pile-k3f9abcd. Check them against the kit for this bucket, or pick
  another bucket. Nothing was changed."
- No pile there: "photos doesn't hold a pile. Pick the bucket your kit names. Nothing was changed."
- Done: "Recovered. Your notes are coming back from pile-k3f9abcd; a big pile takes a few minutes. Pictures and other
  files don't travel through sync yet: if you kept snapshots in a folder, they're there. Your old devices are listed
  under Devices: remove any you no longer have, so their keys stop working."

**Signing in normally to a bucket with a pile** (replaces `BucketInUse`, `cloudflare.rs:199-203`):
> pile-k3f9abcd already holds a pile. If it's yours and the devices that synced it are gone, use Recover with your
> recovery words…. If one of them still works, add this device from there (Settings → Add a device…).

**Another S3 bucket… on a bucket with a pile:**
> This bucket already holds a pile. Type its 24 recovery words to bring it here, or use an empty bucket.
> [________________] **Connect**

**Disconnect…** (replaces `DISCONNECT_ASK`):
> Stop syncing on this device? The pile stays here and in the bucket. To connect this device again later, you'll need
> another device's link or your recovery words.

**The kit page** (the saved HTML):
> **pile Recovery Kit**
> Made 27 Oct 2026 on Sahil's MacBook Pro.
>
> **Where your pile is:** Cloudflare R2. Account ID 0123…cdef. Bucket pile-k3f9abcd.
> Cloudflare login email: ______________________
>
> **Your 24 recovery words:** 1 legal · 2 winner · … · 24 title
>
> **What these words do.** They are the key to your notes. The words alone can't reach your bucket, and your
> Cloudflare login alone can't read your notes. With both, you can get everything back on a new device.
>
> **To get your pile back:** install pile. In Settings → Sync, choose Recover with your recovery words…, type the
> words, sign in with the Cloudflare account above, and pick the bucket above. pile brings back your notes and their
> history, and your pictures and other files.
>
> **Keep it safe.** Print it, or write the words by hand. Keep it with your passport or important papers, and give a
> copy to someone you trust. Don't keep it only on your computer, don't photograph it, and don't write your
> Cloudflare password here. These are not a crypto wallet's words: never type them anywhere but pile. Nobody can
> recover them for you, including whoever helped you set up pile.
>
> Other copy kept at: ______________________

For **Another S3 bucket**, "Where your pile is" reads: "Endpoint https://…, region …, bucket …. To recover, make a
new access key for this bucket in your provider's dashboard."

## 6. Code changes, file by file

`crates/pile-sync`:

- **`src/phrase.rs` (new) and `src/bip39-english.txt`** (the BIP39 list with its MIT notice, `include_str!`).
  - `pub fn words(key: &[u8; 32]) -> [&'static str; 24]`: 256 bits plus the first 8 bits of SHA-256, written 11 bits
    to a word. `sha2` is already a dependency (`Cargo.toml`).
  - `pub fn key(text: &str) -> Result<[u8; 32], PhraseError>`: lowercases, splits on whitespace, commas and leading
    numbers (`"1. legal"`), and accepts whole words or four-letter prefixes.
  - `PhraseError { Count(usize), Unknown { at, typed, nearest }, Checksum }`, whose `Display` is the wording in §5.
  - No new crate.
- **`src/connection.rs`**:
  - Add `pub kit: Option<Kit>` (`Kit { saved, device }`, serde default, skipped when `None`), carried in `link()`.
  - Add `master()`, factored out of `keys()` (lines 255-267).
  - Add `with_master(self, &[u8; 32]) -> Connection`, which `Connection::s3` callers use when words were given.
  - Add `pub fn words(&self) -> io::Result<[&'static str; 24]>`.
  - Add `pub fn holds_pile(store) -> io::Result<bool>` (any `m/`).
  - Add `pub fn opens_pile(store, keys) -> io::Result<bool>`: tries the newest few manifests, then the `j/` notes.
    Manifests aren't locked, so a leaked token may have removed them; the notes are locked.
- **`src/cloudflare.rs`**:
  - Add `Session::recover(account, bucket, key, device, date) -> Result<Made, Failure>`. It shares `mint`, which now
    takes what it accepts: `New | Empty | Pile(&[u8; 32])`. `Pile` requires `m/` and `opens_pile`, then `lock` runs as
    for an existing bucket (`created: false`, so `undo` never deletes it).
  - Add `Failure::WrongWords(bucket)` and `Failure::NoPile(bucket)`, and the new `BucketInUse` text.
  - The key never goes in `Bucket` (`#[derive(Debug)]`, line 452).
- **`src/devices.rs`**: no change. The recovered device is minted, so old devices show as removable.

`crates/pile`:

- **`src/recovery_kit.rs` (new)**: `pub fn page(connection: &Connection, words: &[&str; 24], device: &str, date: &str)
  -> String`, the HTML of §5 with nothing loaded from outside.
- **`src/settings_page.rs`**:
  - Add `Way::Recover` (the words field, then Sign in or Another S3 bucket…).
  - Add `recovering: Option<[u8; 32]>` on the page while a recovery runs, dropped on Back, Cancel or close (never in
    `Debug`, never logged).
  - `Choosing` hides New bucket and calls `recover` while recovering.
  - Add a kit state after `make_bucket` succeeds (`Kit::Showing`, `Kit::Checking([usize; 3])`).
  - Add the Recovery kit row in `connected_part`. **Save Recovery Kit…** goes through `prompt_for_new_path`, writes
    `recovery_kit::page`, then `open_with_system`.
  - S3 connect lists `m/` and asks for words.
  - New wording constants, and `DISCONNECT_ASK` reworded.
  - `ExplainScopes` is editing this file now (the "What will Cloudflare ask for?" list), so this change goes after it
    lands.
- **`src/sync.rs`**:
  - Add `pile sync kit`: asks "Show the recovery words for <bucket>? Anyone who sees them and can get into your
    Cloudflare account can read your notes. [y/N]", then prints the place and the 24 words. This is allowed where
    `link` refuses (lines 649-661): the words carry no token.
  - `pile sync connect` asks "Recovery words (blank for a new pile):" with typing hidden, like `join` (lines 621-631).
  - Setting `kit` once it's checked goes through `change_connection` (≈ line 377), so what `pile sync invite` kept
    meanwhile stays.
- **iOS**: no new bridge. Show words is plain Settings UI, and Save Recovery Kit… is Mac-only.

Docs: `PLAN-sync.md:185-186, 529-530` (the phrase moves from "not yet" to built, with its format), `PLAN-roadmap.md:169,
295` (open question closed), `sync-release.md:47, 634-635` (question 16 answered: words, with iCloud Keychain later
and opt-in).

## 7. Tests that prove recovery works end to end

These are folder-backed, as the existing sync tests are (`crates/pile-sync/tests/common/mod.rs`: `Device`,
`FolderStore`; the stand-in Cloudflare's S3 endpoint is a folder, `cloudflare/tests.rs` `the_macs`, and
`crates/pile/tests/sync_connect.rs` `cloudflare.client(bucket.path())`).

1. **`phrase.rs` unit tests.**
   - BIP39's own 256-bit vectors: `00…00` → "abandon" ×23 then "art"; `ff…ff` → "zoo" ×23 then "vote"; the rest of
     the 24-word vectors from [trezor's vectors.json](https://github.com/trezor/python-mnemonic/blob/master/vectors.json),
     entropy only.
   - Random keys round-trip.
   - Four-letter prefixes, capitals, extra spaces, line breaks and "1." numbering are all accepted.
   - 23 or 25 words → `Count`. A misspelling → `Unknown` with the right position and nearest word. Two words swapped
     → `Checksum` (using a vector where the swap fails the check).
2. **`tests/recovery.rs` (new, folder carrier): *every device lost, the words bring the pile back*.**
   - A Mac writes a day page, a nested note and an edit to an older page, then syncs.
   - Its `TempDir` is dropped. A new `Device` takes the key from `phrase::key(&phrase::words(&master).join(" "))`,
     syncs, and holds the same files, byte for byte.
   - It writes. A second recovered device sees both writers' text.
   - With words for another key (a valid checksum), `opens_pile` is false, nothing is synced, and the bucket's object
     list is unchanged.
   - `devices::list` on the recovered device (minted, its own claim) shows the lost Mac with `Key::Own` and
     `removable`. After `removed(...)` the Mac is gone from the list and its writing stays.
3. **`cloudflare/tests.rs`.**
   - *Recovering takes a bucket holding a pile with its words*: a stand-in whose folder bucket a `Sync` filled.
     `recover` mints one token, the connection's key equals the words' key, the locks end exactly as pile's, and no
     bucket is created or deleted.
   - *Wrong words are refused and their token removed* (`DELETE …/tokens/<id>` asked, no `DELETE …/r2/buckets`).
   - *An empty bucket says no pile is there.*
   - *Signing in without words still refuses a pile's bucket*, with the new text.
4. **`connection.rs` unit tests.**
   - `kit` round-trips through a link, and links from before read with `kit: None`.
   - `with_master` keeps everything but the key.
   - `holds_pile` and `opens_pile` on a folder store: a pile under the key, another key, an empty bucket, and
     manifests removed with only `j/` notes left.
5. **`crates/pile/tests/sync_connect.rs`, through the window.**
   - After sign-in, the kit step shows 24 words and asks for three. A wrong word says which. Right words turn the row
     to "Saved". "Remind me later" leaves the red row.
   - *Recover with your recovery words…*: words → sign in → the stand-in lists the bucket a `Sync` filled →
     **Recover** → `sync::status` shows the bucket, the pages are on disk, and Devices lists the lost Mac with Remove.
   - Another S3 bucket… on a pile's bucket asks for words; wrong words keep nothing (`InMemory` secrets stay empty).
   - Disconnect's question mentions the words.
6. **`recovery_kit.rs` unit test.** The page holds all 24 words in order, the bucket and account ID, and no token, no
   secret, no hex key, no `<script`, and no `http` URL it loads.

The main agent should then run `cargo test -p pile-sync` and `cargo test -p pile --test sync_connect`, with the repo's
`target/` only.

## 8. For Sahil to decide

1. Words as the key itself (A), 24 of them. Or 12 words over a stored key copy (B), which is shorter but changes the
   bucket format.
2. Kit as the last step of sign-in with a red line until checked (G2). Or a hard gate (G1).
3. The HTML page to print. Or a PDF made by pile, which adds a crate.
4. iCloud Keychain later and opt-in (once the Mac app has a provisioning profile). Or never.

## Sources

- 1Password: [Emergency Kit](https://support.1password.com/emergency-kit/), [Secret Key](https://support.1password.com/secret-key-security/)
- Bitwarden: [Forgot master password](https://bitwarden.com/help/forgot-master-password/)
- Standard Notes: [I've forgotten my password](https://standardnotes.com/help/6/i-ve-forgotten-my-password-what-should-i-do)
- Obsidian: [Security and privacy](https://obsidian.md/help/sync/security), [forum: reset vault encryption password](https://forum.obsidian.md/t/how-to-reset-vault-encryption-password/44650)
- Apple: [Advanced Data Protection](https://support.apple.com/en-us/108756), [iCloud data security overview](https://support.apple.com/en-us/102651), [Escrow security for iCloud Keychain](https://support.apple.com/guide/security/escrow-security-for-icloud-keychain-sec3e341e75d/web), [kSecAttrSynchronizable](https://developer.apple.com/documentation/security/ksecattrsynchronizable), [TN3137](https://developer.apple.com/documentation/technotes/tn3137-on-mac-keychains)
- Ente: [Security and privacy FAQ](https://ente.io/help/photos/faq/security-and-privacy)
- Proton: [Recovery phrase](https://proton.me/support/recovery-phrase), [How data recovery works with end-to-end encryption](https://proton.me/blog/data-recovery-end-to-end-encryption)
- BIP39: [BIP-0039 (License: MIT)](https://github.com/bitcoin/bips/blob/master/bip-0039.mediawiki), [english.txt](https://github.com/bitcoin/bips/blob/master/bip-0039/english.txt), [test vectors](https://github.com/trezor/python-mnemonic/blob/master/vectors.json)
- Losses: [NYT on lost bitcoin keys (Chainalysis estimate)](https://www.nytimes.com/2021/01/13/business/tens-of-billions-worth-of-bitcoin-have-been-locked-by-people-who-forgot-their-key.html), [Kaspersky on SparkCat](https://www.kaspersky.com/blog/ios-android-ocr-stealer-sparkcat/52980)
