## Sync

pile works offline on every device, and their writing merges: two devices can write the same page, even the same day, and it stays one page. What carries it between them lives in your own account, never pile's.

Set it up in Settings (⌘,) → Sync & backup:

- **Sign in with Cloudflare** sets it up on your own Cloudflare account, in your browser: pile puts its small server there, with your notes in R2, Cloudflare's storage, and this Mac joins it. pile doesn't keep the sign-in. A free Cloudflare account is enough, and R2 is free up to 10 GB, though turning it on asks for a card.
- **Another S3 bucket…** takes the details of any S3-compatible bucket and tests them before keeping them.
- **Join from another device** takes the link another device gives you.
- **Recover with your recovery words…** brings back a pile's sync when every device is lost.

Once connected, **Add a device…** lets the next device join: on pile's server it shows a code that works once, for ten minutes, and asks you to compare six digits with the new device before it hands over the key. **Remove** takes a device's access away. The **recovery kit** is your key as 24 words: save it when pile asks, because it's the only way back to your notes if every device is lost.

Everything is encrypted on the device before it leaves (XChaCha20-Poly1305, with even the names of what's stored hashed), and the key and the bucket's details stay in the Keychain, never in the pile. pile syncs when it comes to the front, every 30 seconds while it's there, and once as it goes behind.

## Snapshots

pile → Backup Folder… picks a folder for snapshots, such as an external disk, a NAS or iCloud Drive. pile copies the whole pile there, `.pile/` and every page's history included: a minute after it opens, every hour, when the day changes and when it quits. pile → Back Up Now takes one at once.

Each file is stored once, by its content, and nothing in the folder is ever changed or deleted, so a syncing service has nothing to conflict over. Snapshots aren't encrypted: keep them somewhere you trust.

From a terminal, `pile snapshots` lists them, and `pile restore latest --to ~/Restored` restores the newest into a new folder, checking every file against its hash.
