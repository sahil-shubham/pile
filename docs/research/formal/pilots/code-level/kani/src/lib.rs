//! Kani harnesses over pile's code as it is: nothing in `crates/` was changed for these.
//!
//! ```sh
//! source ~/.cache/pile-formal/kani/env.sh
//! cargo kani                                   # every harness
//! cargo kani --harness invite_round_trip       # one
//! ```
//!
//! Each harness names the guarantee or rule it checks (`docs/research/formal/code-level.md`).
#![cfg(kani)]

mod gateway;
mod protocol;

/// A string of up to `N` bytes, any bytes that are UTF-8.
pub(crate) fn any_str<const N: usize>(bytes: &[u8; N]) -> &str {
    let len: usize = kani::any();
    kani::assume(len <= N);
    let s = std::str::from_utf8(&bytes[..len]);
    kani::assume(s.is_ok());
    s.unwrap()
}

/// A string of up to `N` bytes of printable ASCII and space: anything a URL, header or name can
/// carry, which is all the code below reads before refusing.
pub(crate) fn any_ascii<const N: usize>(bytes: &[u8; N]) -> &str {
    let len: usize = kani::any();
    kani::assume(len <= N);
    for &b in &bytes[..len] {
        kani::assume((b' '..=b'~').contains(&b));
    }
    std::str::from_utf8(&bytes[..len]).unwrap()
}
