//! Wall-clock helpers. Every timestamp pile writes is local time with its UTC offset and milliseconds,
//! e.g. `2026-10-08T14:32:51.120+05:30`.

use jiff::Zoned;

pub fn now() -> Zoned {
    Zoned::now()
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
