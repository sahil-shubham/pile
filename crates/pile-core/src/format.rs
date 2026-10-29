//! The sync format (`docs/research/sync-release.md` §5.8): one number for what devices exchange
//! and keep. It covers the log's records, the bucket's layout and manifests (`pile-sync`), and
//! the merge's rules (tie-break and all), since two builds that merge the same edits differently
//! break convergence between them. Format 1 is everything as it was when the number was
//! introduced (2026-10-26).
//!
//! - Every segment says its format on its first line, which is always `<crc32c> <json object>`
//!   whatever the format: the object's `f` (absent: 1, as in every segment written before the
//!   number existed). Format 1 puts it on the segment's opening snap.
//! - Every manifest says the format it's written in and the newest its device reads.
//! - A device writes a newer format only once every device it has seen reads it (`pile-sync`
//!   agrees it, `agree`; until then `writing` stays at what everyone reads). It never says less
//!   than the newest format in the history it has published: a device that can't read that has
//!   to update (there's no way down from a newer format, only a stop and a message).
//! - A device meeting another device's writing in a format it can't read stops taking that
//!   device's new writing and says to update; a build finding a newer format in its own log
//!   opens that page read-only (`DocLog::open` fails with `ErrorKind::Unsupported`) instead of
//!   taking the records it can't read for damage.
//!
//! A new format ships in two steps: a build that reads it, then one that writes it.

use std::cell::Cell;
use std::io;
use std::path::Path;

/// The format every build reads.
pub const FIRST: u32 = 1;
/// The newest format this build reads.
pub const READS: u32 = 1;
/// The newest format this build writes (once every device seen reads it).
pub const WRITES: u32 = 1;

thread_local! {
    /// Another build's (reads, writes), played on this thread (`playing`).
    static PLAYING: Cell<Option<(u32, u32)>> = const { Cell::new(None) };
}

/// The newest format read on this thread: this build's, unless a test plays another.
pub fn reads() -> u32 {
    PLAYING.with(|p| p.get()).map_or(READS, |(reads, _)| reads)
}

/// The newest format written on this thread: this build's, unless a test plays another.
pub fn writes() -> u32 {
    PLAYING.with(|p| p.get()).map_or(WRITES, |(_, writes)| writes)
}

/// Runs `f` with this thread's history reading and writing as a build that reads and writes
/// these formats would: for tests of devices on older and newer builds (`pile_sync`'s
/// `Sync::with_formats` does the same for sync).
pub fn playing<R>(reads: u32, writes: u32, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<(u32, u32)>);
    impl Drop for Restore {
        fn drop(&mut self) {
            PLAYING.with(|p| p.set(self.0));
        }
    }
    let _restore = Restore(PLAYING.with(|p| p.replace(Some((reads, writes)))));
    f()
}

/// `.pile/format`: the format sync last agreed this pile writes.
fn agreed_file(private: &Path) -> std::path::PathBuf {
    private.join("format")
}

/// The format this pile writes now: what sync agreed, never past what this build writes. A
/// pile that never synced writes the first.
pub fn writing(private: &Path) -> u32 {
    crate::disk::read_to_string(&agreed_file(private))
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(FIRST)
        .clamp(FIRST, writes())
}

/// Records the format this pile writes from now on (clamped to what this build writes).
pub fn agree(private: &Path, format: u32) -> io::Result<()> {
    let format = format.clamp(FIRST, writes());
    if writing(private) == format && crate::disk::exists(&agreed_file(private)) {
        return Ok(());
    }
    crate::save::write_atomic(&agreed_file(private), format!("{format}\n").as_bytes()).map(|_| ())
}

/// The format a segment's bytes say they're in: its first line's `f`. A first line that doesn't
/// verify (damage, which the log's reading handles) and one with no `f` read as format 1.
pub fn of_segment(bytes: &[u8]) -> u32 {
    #[derive(serde::Deserialize)]
    struct First {
        f: Option<u32>,
    }
    let Some(end) = bytes.iter().position(|&b| b == b'\n') else {
        return FIRST;
    };
    let line = &bytes[..end];
    if line.len() < 10 || line[8] != b' ' {
        return FIRST;
    }
    let crc = std::str::from_utf8(&line[..8])
        .ok()
        .and_then(|hex| u32::from_str_radix(hex, 16).ok());
    if crc != Some(crc32c::crc32c(&line[9..])) {
        return FIRST;
    }
    serde_json::from_slice::<First>(&line[9..])
        .ok()
        .and_then(|first| first.f)
        .unwrap_or(FIRST)
}

/// The format of the segment at `path`, from its first line (`of_segment`).
pub fn of_file(path: &Path) -> io::Result<u32> {
    use std::io::Read;
    // The first line is a snap: a few hundred bytes. Read until a newline, in pieces.
    let mut file = crate::disk::open(path, &crate::disk::Open::read())?;
    let mut bytes = Vec::new();
    let mut piece = [0u8; 1024];
    loop {
        let n = file.read(&mut piece)?;
        bytes.extend_from_slice(&piece[..n]);
        if n == 0 || piece[..n].contains(&b'\n') || bytes.len() > 1 << 20 {
            break;
        }
    }
    Ok(of_segment(&bytes))
}

/// The error a page in a newer format opens with.
pub fn newer_error(what: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        format!(
            "{what} was written by a newer version of pile; update pile on this device to edit it"
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(json: &str) -> Vec<u8> {
        let mut out = format!("{:08x} ", crc32c::crc32c(json.as_bytes())).into_bytes();
        out.extend_from_slice(json.as_bytes());
        out.push(b'\n');
        out
    }

    #[test]
    fn a_segment_says_its_format_on_its_first_line_and_none_said_is_the_first() {
        assert_eq!(of_segment(&line(r#"{"k":"snap","s":0,"f":1}"#)), 1);
        assert_eq!(of_segment(&line(r#"{"k":"snap","s":0}"#)), 1, "from before");
        // A format this build doesn't know, whatever its first record is.
        assert_eq!(of_segment(&line(r#"{"k":"whatever","f":7}"#)), 7);
        // Damage isn't a format.
        let mut torn = line(r#"{"k":"snap","f":7}"#);
        torn[12] ^= 1;
        assert_eq!(of_segment(&torn), 1);
        assert_eq!(of_segment(b""), 1);
        assert_eq!(of_segment(b"0000"), 1);
    }

    #[test]
    fn a_pile_writes_what_sync_agreed_never_past_this_build() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(writing(dir.path()), FIRST, "never synced");
        agree(dir.path(), 1).unwrap();
        assert_eq!(writing(dir.path()), 1);
        agree(dir.path(), WRITES + 5).unwrap();
        assert_eq!(writing(dir.path()), WRITES, "never past this build");
        std::fs::write(dir.path().join("format"), "nonsense").unwrap();
        assert_eq!(writing(dir.path()), FIRST);
    }
}
