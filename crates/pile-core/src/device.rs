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

/// This device's writer id, from `state/writer`; made the first time. A file that doesn't hold
/// an id is replaced by a new one: a new writer is always safe, sharing one never is.
pub fn writer(state: &Path) -> io::Result<String> {
    let path = state.join("writer");
    loop {
        match std::fs::read_to_string(&path) {
            Ok(text) if Ulid::from_string(text.trim()).is_ok() => {
                return Ok(text.trim().to_owned());
            }
            Ok(_) => {
                save::write_atomic(&path, Ulid::generate().to_string().as_bytes())?;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                std::fs::create_dir_all(state)?;
                // Two processes starting at once: whichever writes first is the device's id.
                save::write_new(&path, Ulid::generate().to_string().as_bytes())?;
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
        let first = writer(dir.path()).unwrap();
        assert!(is_writer(&first));
        assert_eq!(
            writer(dir.path()).unwrap(),
            first,
            "the same id every launch"
        );
        std::fs::write(dir.path().join("writer"), "not an id").unwrap();
        let next = writer(dir.path()).unwrap();
        assert!(is_writer(&next));
        assert_ne!(next, first);
    }
}
