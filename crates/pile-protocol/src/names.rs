//! The names in a pile's bucket and what a device may do with each
//! (`docs/research/sync-server.md` §4.3, the bucket's layout in `docs/PLAN-sync.md`). Every
//! name pile writes is a keyed hash in hex under a one-letter prefix, so the server can tell
//! what kind of thing a name is without being able to tell anything else.
//!
//! | Name | Holds | A device may |
//! |---|---|---|
//! | `c/<32 hex>` | a history chunk | write once, read |
//! | `o/<32 hex>` | a snapshot | write once, read |
//! | `j/<32 hex>` | a note of a join or removal, from before the server | write once, read |
//! | `m/<32 hex>/<digits>` | a device's manifests, under its own prefix | write once and remove under its own prefix; read all |
//! | `probe/<32 hex>` | the connection check | write once, read, remove |
//! | `s/…` | the server's own notes: devices, invites | nothing: the server's alone, never listed |
//!
//! Anything else a device may read if it's there, and never write.

/// What a name is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind<'a> {
    Chunk,
    Object,
    Join,
    /// `prefix` is `m/<32 hex>/`.
    Manifest { prefix: &'a str },
    Probe,
    Server,
    Other,
}

/// The longest name the server takes.
pub const MAX_NAME: usize = 512;

/// A name pile can use: lowercase letters, digits, `.`, `-`, `_` and `/` between parts, none of
/// them empty, `.` or `..`. Nothing that needs escaping in a URL, so a name is signed as it's
/// sent.
pub fn valid(name: &str) -> bool {
    valid_prefix(name) && !name.is_empty() && !name.ends_with('/')
}

/// A prefix to list by: a name, a name's start (`m/`), or nothing (everything).
pub fn valid_prefix(prefix: &str) -> bool {
    prefix.len() <= MAX_NAME
        && prefix
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b'_' | b'/'))
        && !prefix.starts_with('/')
        && prefix
            .split('/')
            .enumerate()
            .all(|(i, part)| {
                let last = i == prefix.split('/').count() - 1;
                (last || !part.is_empty()) && part != "." && part != ".."
            })
}

fn hex32(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// What `name` is; `None` if it isn't `valid`.
pub fn kind(name: &str) -> Option<Kind<'_>> {
    if !valid(name) {
        return None;
    }
    if name.starts_with("s/") {
        return Some(Kind::Server);
    }
    let (head, rest) = name.split_once('/')?;
    Some(match head {
        "c" if hex32(rest) => Kind::Chunk,
        "o" if hex32(rest) => Kind::Object,
        "j" if hex32(rest) => Kind::Join,
        "probe" if hex32(rest) => Kind::Probe,
        "m" => match rest.split_once('/') {
            Some((writer, seq))
                if hex32(writer)
                    && (1..=20).contains(&seq.len())
                    && seq.bytes().all(|b| b.is_ascii_digit()) =>
            {
                Kind::Manifest {
                    prefix: &name[..2 + 32 + 1],
                }
            }
            _ => Kind::Other,
        },
        _ => Kind::Other,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn each_kind_of_name_is_told_apart_by_its_shape() {
        assert_eq!(kind(&format!("c/{H}")), Some(Kind::Chunk));
        assert_eq!(kind(&format!("o/{H}")), Some(Kind::Object));
        assert_eq!(kind(&format!("j/{H}")), Some(Kind::Join));
        assert_eq!(kind(&format!("probe/{H}")), Some(Kind::Probe));
        assert_eq!(
            kind(&format!("m/{H}/000000000012")),
            Some(Kind::Manifest { prefix: &format!("m/{H}/") })
        );
        assert_eq!(kind("s/d/x.json"), Some(Kind::Server));
        // Near misses are someone else's: readable if there, never written.
        for other in [
            format!("c/{}", &H[1..]),
            format!("c/{H}0"),
            format!("c/{}", H.replace('a', "g")),
            format!("m/{H}/"),
            format!("m/{H}/12x"),
            format!("m/{H}/{}", "1".repeat(21)),
            format!("m/{H}"),
            format!("m/{H}/1/2"),
            "i/x".into(),
            "notes.md".into(),
        ] {
            assert!(matches!(kind(&other), Some(Kind::Other) | None), "{other}");
            assert_ne!(kind(&other), Some(Kind::Chunk));
        }
    }

    #[test]
    fn names_that_would_need_escaping_or_climb_out_are_refused() {
        for bad in ["", "/c/x", "c//x", "c/./x", "c/../x", "C/x", "c/x y", "c/x?y", "c/x%2f", "c/ü", "c/x/"] {
            assert!(!valid(bad), "{bad:?}");
        }
        assert!(!valid(&"a".repeat(MAX_NAME + 1)));
        for prefix in ["", "m/", "probe/", &format!("m/{H}/")] {
            assert!(valid_prefix(prefix), "{prefix:?}");
        }
        assert!(!valid_prefix("../"));
        assert!(!valid_prefix("m//"));
    }
}
