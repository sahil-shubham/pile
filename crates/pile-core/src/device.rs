//! Who this device is to its piles: one writer id per install (a ULID), kept outside every pile
//! (`docs/PLAN-sync.md`, "The model"). Kept inside, it would travel with every copy of the pile
//! and two devices would write as one.

use std::io;
use std::path::{Path, PathBuf};

use ulid::Ulid;

use crate::save;

/// Where pile keeps what belongs to this device rather than to a pile:
/// `~/Library/Application Support/pile`, which on iOS is inside the app's container.
pub fn state_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Application Support/pile"))
}

/// This machine as its system knows it: the Mac's hardware UUID. `None` where there's none to ask
/// (the iPhone passes its own, `identifierForVendor`, to `writer`).
pub fn machine() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let mut id = [0u8; 16];
        let wait = libc::timespec {
            tv_sec: 1,
            tv_nsec: 0,
        };
        // SAFETY: a 16-byte buffer for the UUID and a valid timeout, as gethostuuid(2) asks.
        if unsafe { libc::gethostuuid(id.as_mut_ptr(), &wait) } == 0 {
            return Some(id.iter().map(|b| format!("{b:02x}")).collect());
        }
    }
    None
}

/// This device's writer id, from `state/writer`; made the first time. The file also holds which
/// machine it was made on (a hash of `machine`): a copy of it on another machine (a home folder
/// restored or migrated to a new Mac, a cloned disk) gets a new id there, so two machines never
/// write as one. A file that doesn't hold an id is replaced by a new one: a new writer is always
/// safe, sharing one never is. An id from before machines were recorded is kept, and the machine
/// it's first read on recorded.
pub fn writer(state: &Path, machine: Option<&str>) -> io::Result<String> {
    let path = state.join("writer");
    let here = machine
        .map(|m| blake3::hash(format!("pile machine {m}").as_bytes()).to_hex()[..32].to_owned());
    let record = |id: &str| match &here {
        Some(here) => format!("{id}\nmachine {here}\n"),
        None => format!("{id}\n"),
    };
    loop {
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let mut lines = text.lines();
                let id = lines.next().unwrap_or_default().trim().to_owned();
                let recorded = lines
                    .find_map(|l| l.strip_prefix("machine "))
                    .map(str::trim);
                if Ulid::from_string(&id).is_err() {
                    save::write_atomic(&path, record(&Ulid::generate().to_string()).as_bytes())?;
                    continue;
                }
                match (recorded, &here) {
                    // Made on another machine: this one writes as someone new.
                    (Some(recorded), Some(here)) if recorded != here => {
                        save::write_atomic(
                            &path,
                            record(&Ulid::generate().to_string()).as_bytes(),
                        )?;
                        continue;
                    }
                    (None, Some(_)) => {
                        save::write_atomic(&path, record(&id).as_bytes())?;
                    }
                    _ => {}
                }
                return Ok(id);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                std::fs::create_dir_all(state)?;
                // Two processes starting at once: whichever writes first is the device's id.
                save::write_new(&path, record(&Ulid::generate().to_string()).as_bytes())?;
            }
            Err(e) => return Err(e),
        }
    }
}

/// Whether `name` could be a writer id (for folders under `log/<doc-id>/`).
pub fn is_writer(name: &str) -> bool {
    Ulid::from_string(name).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_keeps_one_writer_and_a_damaged_one_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let first = writer(dir.path(), Some("mac-a")).unwrap();
        assert!(is_writer(&first));
        assert_eq!(
            writer(dir.path(), Some("mac-a")).unwrap(),
            first,
            "the same id every launch"
        );
        std::fs::write(dir.path().join("writer"), "not an id").unwrap();
        let next = writer(dir.path(), Some("mac-a")).unwrap();
        assert!(is_writer(&next));
        assert_ne!(next, first);
    }

    #[test]
    fn a_writer_copied_to_another_machine_becomes_a_new_one_there() {
        let dir = tempfile::tempdir().unwrap();
        let mine = writer(dir.path(), Some("mac-a")).unwrap();
        // The same folder, restored onto a new Mac.
        let theirs = writer(dir.path(), Some("mac-b")).unwrap();
        assert_ne!(theirs, mine);
        assert_eq!(writer(dir.path(), Some("mac-b")).unwrap(), theirs);
        // An id from before machines were recorded is kept, and bound to where it's read.
        std::fs::write(dir.path().join("writer"), format!("{mine}\n")).unwrap();
        assert_eq!(writer(dir.path(), Some("mac-a")).unwrap(), mine);
        assert_ne!(writer(dir.path(), Some("mac-c")).unwrap(), mine);
    }

    #[test]
    fn this_mac_has_a_machine_id() {
        let id = machine();
        assert!(id.is_some_and(|id| id.len() == 32 && id != "0".repeat(32)));
    }
}
