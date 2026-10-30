//! Wall-clock helpers. Every timestamp pile writes is local time with its UTC offset and milliseconds,
//! e.g. `2026-10-08T14:32:51.120+05:30`.

use std::cell::RefCell;

use jiff::{Timestamp, Zoned};

thread_local! {
    /// The time `now` says on this thread instead of the wall clock's (`set_now`).
    static FIXED: RefCell<Option<Zoned>> = const { RefCell::new(None) };
}

pub fn now() -> Zoned {
    FIXED
        .with(|fixed| fixed.borrow().clone())
        .unwrap_or_else(Zoned::now)
}

/// The instant `now` says, without its time zone: the clock alone, for a check made at every
/// key that needs the date only now and then (no time-zone lookup).
pub fn timestamp() -> Timestamp {
    FIXED
        .with(|fixed| fixed.borrow().as_ref().map(Zoned::timestamp))
        .unwrap_or_else(Timestamp::now)
}

/// Sets what `now` says on this thread, or (`None`) gives it back to the wall clock. For tests
/// that need the day to change: a test runs the app's UI on its own thread, so tests running at
/// once don't see each other's time. Threads pile starts (a page's writer) keep the wall clock.
#[doc(hidden)]
pub fn set_now(at: Option<Zoned>) {
    FIXED.with(|fixed| *fixed.borrow_mut() = at);
}

/// RFC 3339 with milliseconds and the UTC offset, as recorded in the edit log.
pub fn stamp(at: &Zoned) -> String {
    at.strftime("%Y-%m-%dT%H:%M:%S%.3f%:z").to_string()
}

/// RFC 3339 to the second, as written in page frontmatter.
pub fn stamp_seconds(at: &Zoned) -> String {
    at.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_carry_offset_and_milliseconds() {
        let at: Zoned = "2026-10-08T14:32:51.120[Asia/Kolkata]".parse().unwrap();
        assert_eq!(stamp(&at), "2026-10-08T14:32:51.120+05:30");
        assert_eq!(stamp_seconds(&at), "2026-10-08T14:32:51+05:30");
    }
}
