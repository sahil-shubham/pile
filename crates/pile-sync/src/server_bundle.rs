//! pile's server as pile.app carries it: the Worker's modules in one file,
//! `Contents/Resources/pile-server.bundle`, built once with the app (`scripts/bundle.sh`, the
//! deploy tool's `bundle` command, `pile_server_worker::deploy::bundle::Bundle::pack`) beside its
//! SHA-256 (`pile-server.bundle.sha256`). Settings uploads it to Cloudflare as it is: pile never
//! builds the Worker itself. The bundle's hash is what the Worker is told it runs (the
//! `PILE_BUNDLE` binding, said back in `hello`), so Settings knows when pile.app carries a newer one.
//!
//! The file: each module, main module first, as a header line `<name>\t<content type>\t<length>\n`
//! and then exactly that many bytes.

use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// The file's name in pile.app's Resources.
pub const FILE: &str = "pile-server.bundle";

/// The runtime behaviour the Worker is written for (the deploy tool's `COMPATIBILITY_DATE`).
pub const COMPATIBILITY_DATE: &str = "2026-09-01";

/// The Durable Object class the Worker exports, and the migration that makes it (on the first
/// upload only).
pub const DOORBELL_CLASS: &str = "Doorbell";
const MIGRATION_TAG: &str = "v1";

/// One of the Worker's modules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    pub name: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// The Worker, ready to upload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerBundle {
    pub modules: Vec<Module>,
    /// The SHA-256 of the file, lowercase hex.
    pub sha256: String,
    /// The file's size.
    pub size: usize,
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("pile's server bundle {what}"))
}

impl ServerBundle {
    pub fn parse(bytes: &[u8]) -> io::Result<ServerBundle> {
        let mut modules = Vec::new();
        let mut rest = bytes;
        while !rest.is_empty() {
            let end = rest.iter().position(|&b| b == b'\n').ok_or_else(|| bad("has a header without its end"))?;
            let header = std::str::from_utf8(&rest[..end]).map_err(|_| bad("has a header that isn't text"))?;
            let mut parts = header.split('\t');
            let (Some(name), Some(content_type), Some(len), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
                return Err(bad("has a header that isn't name, type and length"));
            };
            let len: usize = len.parse().map_err(|_| bad("has a length that isn't a number"))?;
            rest = &rest[end + 1..];
            if rest.len() < len || name.is_empty() {
                return Err(bad("is cut short"));
            }
            modules.push(Module { name: name.to_owned(), content_type: content_type.to_owned(), bytes: rest[..len].to_vec() });
            rest = &rest[len..];
        }
        if modules.is_empty() {
            return Err(bad("is empty"));
        }
        Ok(ServerBundle { modules, sha256: pile_protocol::hex(&Sha256::digest(bytes)), size: bytes.len() })
    }

    /// The bundle at `path`, checked against the SHA-256 beside it (`<path>.sha256`) when
    /// there is one.
    pub fn read(path: &Path) -> io::Result<ServerBundle> {
        let bytes = std::fs::read(path).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
        let bundle = ServerBundle::parse(&bytes)?;
        let mut beside = path.as_os_str().to_owned();
        beside.push(".sha256");
        if let Ok(said) = std::fs::read_to_string(PathBuf::from(beside)) {
            let said = said.split_whitespace().next().unwrap_or_default();
            if said != bundle.sha256 {
                return Err(bad(&format!("isn't the one built ({said} expected, {} found)", bundle.sha256)));
            }
        }
        Ok(bundle)
    }

    /// Where this build of pile keeps its bundle: `PILE_SERVER_BUNDLE` when set (a build run
    /// from `target/`), else pile.app's Resources (`../Resources` from the binary on the Mac,
    /// beside it in an iOS app).
    pub fn shipped_path() -> Option<PathBuf> {
        if let Some(path) = std::env::var_os("PILE_SERVER_BUNDLE").filter(|p| !p.is_empty()) {
            return Some(PathBuf::from(path));
        }
        let exe = std::env::current_exe().ok()?;
        let dir = exe.parent()?;
        [dir.join("../Resources").join(FILE), dir.join(FILE)].into_iter().find(|p| p.is_file())
    }

    /// This build's bundle, if it carries one.
    pub fn shipped() -> Option<io::Result<ServerBundle>> {
        ServerBundle::shipped_path().map(|path| ServerBundle::read(&path))
    }

    /// The script upload's multipart body, with its content type: the metadata (the main
    /// module, the runtime's date, `bindings`, and on the first upload the Durable Object's
    /// migration), then each module as its own part.
    pub fn upload(&self, bindings: Vec<Value>, first: bool, boundary: &str) -> (String, Vec<u8>) {
        let mut metadata = json!({
            "main_module": self.modules[0].name,
            "compatibility_date": COMPATIBILITY_DATE,
            "bindings": bindings,
        });
        if first {
            metadata["migrations"] = json!({ "new_tag": MIGRATION_TAG, "new_sqlite_classes": [DOORBELL_CLASS] });
        }
        let mut body = Vec::with_capacity(self.size + 4096);
        let mut part = |name: &str, content_type: &str, bytes: &[u8]| {
            body.extend_from_slice(
                format!(
                    "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"{name}\"\r\n\
                     Content-Type: {content_type}\r\n\r\n"
                )
                .as_bytes(),
            );
            body.extend_from_slice(bytes);
            body.extend_from_slice(b"\r\n");
        };
        part("metadata", "application/json", metadata.to_string().as_bytes());
        for module in &self.modules {
            part(&module.name, &module.content_type, &module.bytes);
        }
        body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        (format!("multipart/form-data; boundary={boundary}"), body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up bundle: a main module and a wasm one.
    fn for_tests() -> ServerBundle {
        let file = b"shim.js\tapplication/javascript+module\t10\nexport {}\nindex_bg.wasm\tapplication/wasm\t4\n\0asm";
        ServerBundle::parse(file).expect("a well-formed bundle")
    }

    #[test]
    fn reads_what_the_deploy_tool_packs() {
        use pile_server_worker::deploy::bundle::{Bundle, Module as Built};
        let built = Bundle {
            modules: vec![
                Built { name: "shim.js".into(), content_type: "application/javascript+module", bytes: b"import x\n\tfrom".to_vec() },
                Built { name: "index_bg.wasm".into(), content_type: "application/wasm", bytes: vec![0, 10, 9, 255] },
                Built { name: "snippets/a/inline0.js".into(), content_type: "application/javascript+module", bytes: Vec::new() },
            ],
            wasm_size: 4,
            wasm_gzip_size: 4,
        };
        let packed = built.pack();
        let read = ServerBundle::parse(&packed).unwrap();
        assert_eq!(read.modules.len(), 3);
        for (a, b) in read.modules.iter().zip(&built.modules) {
            assert_eq!((a.name.as_str(), a.content_type.as_str(), &a.bytes), (b.name.as_str(), b.content_type, &b.bytes));
        }
        assert_eq!(read.sha256, pile_protocol::hex(&Sha256::digest(&packed)));
        assert_eq!(read.size, packed.len());
    }

    #[test]
    fn a_damaged_bundle_is_refused() {
        for bytes in [&b""[..], b"shim.js\tx\t9\nshort", b"shim.js\tx\n", b"shim.js\tx\tnine\n", b"no end"] {
            assert!(ServerBundle::parse(bytes).is_err(), "{:?}", String::from_utf8_lossy(bytes));
        }
    }

    #[test]
    fn a_bundle_not_matching_its_hash_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        std::fs::write(&path, b"shim.js\tapplication/javascript+module\t2\n{}").unwrap();
        let good = ServerBundle::read(&path).unwrap();
        std::fs::write(dir.path().join(format!("{FILE}.sha256")), format!("{}  {FILE}\n", good.sha256)).unwrap();
        assert_eq!(ServerBundle::read(&path).unwrap(), good);
        std::fs::write(&path, b"shim.js\tapplication/javascript+module\t2\n[]").unwrap();
        assert!(ServerBundle::read(&path).unwrap_err().to_string().contains("isn't the one built"));
    }

    #[test]
    fn the_first_upload_makes_the_doorbell_and_later_ones_keep_it() {
        let bundle = for_tests();
        let (kind, body) = bundle.upload(vec![json!({"type": "plain_text", "name": "X", "text": "y"})], true, "b0");
        assert_eq!(kind, "multipart/form-data; boundary=b0");
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("\"main_module\":\"shim.js\""), "{text}");
        assert!(text.contains("\"new_sqlite_classes\":[\"Doorbell\"]"), "{text}");
        assert!(text.contains("name=\"index_bg.wasm\""), "{text}");
        assert!(text.ends_with("--b0--\r\n"));
        let (_, later) = bundle.upload(Vec::new(), false, "b1");
        assert!(!String::from_utf8_lossy(&later).contains("migrations"));
    }
}
