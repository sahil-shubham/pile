//! How files reach pile from outside (`PLAN-v0-core-flows.md` §7):
//!
//! - Finder (double-click, Open With) and drops on the Dock icon arrive as `file://` URLs.
//! - `pile path[:line]` in a terminal hands the path to the running app (or starts it) through
//!   Launch Services as a `pile://open?path=…&line=…` URL, and a bare `pile` from the installed
//!   app's link just brings it forward, so there's only ever one pile writing your files. Without
//!   an installed pile.app it runs in place.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Something to open, with the caret on `line` (1-based) if given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub path: PathBuf,
    pub line: Option<usize>,
}

/// Reads a URL the system hands the app: `file:///…` or `pile://open?path=…&line=…`.
pub fn parse_url(url: &str) -> Option<Request> {
    if let Some(rest) = url.strip_prefix("file://") {
        let path = rest.strip_prefix("localhost").unwrap_or(rest);
        return Some(Request {
            path: PathBuf::from(decode(path)?),
            line: None,
        });
    }
    let query = url.strip_prefix("pile://open?")?;
    let mut request = Request {
        path: PathBuf::new(),
        line: None,
    };
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=')?;
        match key {
            "path" => request.path = PathBuf::from(decode(value)?),
            "line" => request.line = value.parse().ok().filter(|n| *n > 0),
            _ => {}
        }
    }
    (request.path.is_absolute()).then_some(request)
}

/// `pile notes/idea.md:12` → the absolute path and line. A `:N` suffix only counts as a line
/// when the whole argument isn't itself an existing path.
pub fn parse_arg(arg: &str, cwd: &Path) -> Request {
    let absolute = |p: &str| {
        let path = Path::new(p);
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            cwd.join(path)
        }
    };
    if !absolute(arg).exists()
        && let Some((path, line)) = arg.rsplit_once(':')
        && let Ok(line) = line.parse::<usize>()
    {
        return Request {
            path: absolute(path),
            line: Some(line).filter(|n| *n > 0),
        };
    }
    Request {
        path: absolute(arg),
        line: None,
    }
}

/// The `pile://` URL for a request.
pub fn url(request: &Request) -> String {
    let mut url = format!(
        "pile://open?path={}",
        encode(&request.path.to_string_lossy())
    );
    if let Some(line) = request.line {
        url.push_str(&format!("&line={line}"));
    }
    url
}

/// Hands the request to pile.app through Launch Services, or with no request just brings pile
/// forward (starting it if needed). Returns false when no pile.app is installed, in which case
/// the caller runs pile itself.
pub fn hand_off(request: Option<&Request>) -> bool {
    let mut open = Command::new("/usr/bin/open");
    open.args(["-b", "quest.pile"]);
    if let Some(request) = request {
        open.arg(url(request));
    }
    open.status().is_ok_and(|status| status.success())
}

/// Whether this is the installed app's binary run from a terminal (through the `pile` link), as
/// opposed to Launch Services starting pile.app (its parent is then launchd) or a dev build.
pub fn from_terminal() -> bool {
    let in_bundle = std::env::current_exe()
        .is_ok_and(|exe| exe.to_string_lossy().contains(".app/Contents/MacOS/"));
    in_bundle && std::os::unix::process::parent_id() != 1
}

fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_round_trip_paths_with_spaces_and_unicode() {
        let request = Request {
            path: "/Users/s/My Notes/café #1.md".into(),
            line: Some(12),
        };
        assert_eq!(
            url(&request),
            "pile://open?path=/Users/s/My%20Notes/caf%C3%A9%20%231.md&line=12"
        );
        assert_eq!(parse_url(&url(&request)), Some(request));
        assert_eq!(
            parse_url("file:///Users/s/My%20Notes/a.md"),
            Some(Request {
                path: "/Users/s/My Notes/a.md".into(),
                line: None
            })
        );
        assert_eq!(parse_url("pile://open?path=relative.md"), None);
        assert_eq!(parse_url("https://example.com"), None);
    }

    #[test]
    fn a_line_suffix_is_a_line_unless_the_file_is_named_that_way() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("odd:3"), "").unwrap();
        let line = parse_arg("notes/a.md:12", dir.path());
        assert_eq!(
            line,
            Request {
                path: dir.path().join("notes/a.md"),
                line: Some(12)
            }
        );
        assert_eq!(
            parse_arg("odd:3", dir.path()),
            Request {
                path: dir.path().join("odd:3"),
                line: None
            }
        );
        assert_eq!(
            parse_arg("/abs/b.md", dir.path()),
            Request {
                path: "/abs/b.md".into(),
                line: None
            }
        );
    }
}
