# Security

Please report a security problem privately, not in a public issue: through GitHub's private vulnerability
reporting on [sahil-shubham/pile](https://github.com/sahil-shubham/pile/security/advisories/new), or by email to
hello@sahil-shubham.in. Say what you found, how to reproduce it and which version or commit you ran. The fix's
advisory credits you unless you'd rather it didn't.

What counts most:

- **Data loss**: anything that makes pile lose, corrupt or silently overwrite writing (the edit log, saves,
  snapshots, merges from other devices).
- **Sync encryption**: anything that lets the bucket, its token or anyone without a device key read or alter
  notes, or that weakens the keys, the recovery kit or the device links (`crates/pile-sync`).
- **The server Worker**: pile's Cloudflare Worker (`crates/pile-server-worker`, `crates/pile-server`) and the
  native server (`crates/pile-server-native`), and the deploy that puts the Worker in your Cloudflare account.
- **Share links**: anything that lets a share expose more than the note and images it publishes, or reach
  another share's files (`crates/pile-share`).

Fixes go into the latest release only.
