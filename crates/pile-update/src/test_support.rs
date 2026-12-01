//! Updating against a server of the test's own (feature `test-support`, and this crate's tests):
//! a throwaway signing key as CI's, the manifest and tarballs a release publishes, a plain HTTP
//! server, and on macOS a whole release of an ad hoc signed `pile.app`.

use std::io::{BufRead, BufReader, Cursor, Write};
use std::net::TcpListener;
#[cfg(target_os = "macos")]
use std::path::Path;

use flate2::Compression;
use flate2::write::GzEncoder;
use sha2::{Digest, Sha256};

use crate::Asset;
#[cfg(target_os = "macos")]
use crate::{Install, Updater};

/// A throwaway signing key, as CI's: its public half as the app embeds it.
pub struct Key {
    pair: minisign::KeyPair,
}

impl Key {
    pub fn new() -> Self {
        Self {
            pair: minisign::KeyPair::generate_unencrypted_keypair().unwrap(),
        }
    }

    pub fn public(&self) -> String {
        self.pair.pk.to_base64()
    }

    /// `minisign -S -t <comment>`'s `.minisig` contents.
    pub fn sign(&self, bytes: &[u8], comment: &str) -> String {
        minisign::sign(
            Some(&self.pair.pk),
            &self.pair.sk,
            Cursor::new(bytes),
            Some(comment),
            None,
        )
        .unwrap()
        .to_string()
    }

    /// The manifest entry CI writes for `bytes` released as `name` in `version`.
    pub fn asset(&self, name: &str, version: &str, bytes: &[u8]) -> Asset {
        Asset {
            name: name.into(),
            sha256: hex(&Sha256::digest(bytes)),
            size: bytes.len() as u64,
            signature: self.sign(bytes, &format!("pile {version} {name}")),
        }
    }
}

impl Default for Key {
    fn default() -> Self {
        Self::new()
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// `latest.json` for `version` with `assets` by key, notes "Faster.".
pub fn manifest_json(version: &str, assets: &[(&str, &Asset)]) -> Vec<u8> {
    let assets: serde_json::Map<String, serde_json::Value> = assets
        .iter()
        .map(|(key, asset)| {
            (
                (*key).to_owned(),
                serde_json::json!({
                    "name": asset.name,
                    "sha256": asset.sha256,
                    "size": asset.size,
                    "signature": asset.signature,
                }),
            )
        })
        .collect();
    serde_json::to_vec(&serde_json::json!({
        "version": version,
        "date": "2026-10-13T12:00:00Z",
        "notes": "Faster.",
        "assets": assets,
    }))
    .unwrap()
}

/// A gzipped tarball of `(path, mode, contents)`.
pub fn tar_gz(files: &[(&str, u32, &[u8])]) -> Vec<u8> {
    let mut builder = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
    for (path, mode, contents) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(contents.len() as u64);
        header.set_mode(*mode);
        header.set_cksum();
        builder.append_data(&mut header, path, *contents).unwrap();
    }
    builder.into_inner().unwrap().finish().unwrap()
}

/// A plain HTTP/1.1 server on localhost serving `files` by path, 404 otherwise. Returns its origin.
pub fn serve(files: Vec<(String, Vec<u8>)>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request = String::new();
            if reader.read_line(&mut request).is_err() {
                continue;
            }
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).map_or(true, |n| n == 0) || line == "\r\n" {
                    break;
                }
            }
            let path = request.split(' ').nth(1).unwrap_or_default();
            let (status, body): (&str, &[u8]) = match files.iter().find(|(p, _)| p == path) {
                Some((_, body)) => ("200 OK", body),
                None => ("404 Not Found", b"not found"),
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(body);
        }
    });
    origin
}

/// A signed `pile.app` at `at`: `/usr/bin/true` as its binary, `marker` in its resources, signed
/// ad hoc as `identifier` (a local build's signature, which only matches another ad hoc one).
#[cfg(target_os = "macos")]
pub fn mac_bundle(at: &Path, identifier: &str, marker: &str) {
    let macos = at.join("Contents/MacOS");
    std::fs::create_dir_all(&macos).unwrap();
    std::fs::copy("/usr/bin/true", macos.join("pile")).unwrap();
    std::fs::create_dir_all(at.join("Contents/Resources")).unwrap();
    std::fs::write(at.join("Contents/Resources/marker"), marker).unwrap();
    std::fs::write(
        at.join("Contents/Info.plist"),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>{identifier}</string>
<key>CFBundleExecutable</key><string>pile</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>"#
        ),
    )
    .unwrap();
    let status = std::process::Command::new("/usr/bin/codesign")
        .args(["--force", "--sign", "-"])
        .arg(at)
        .output()
        .unwrap();
    assert!(status.status.success(), "{status:?}");
}

/// The update's tarball, as `scripts/dist-macos.sh` makes it: `pile.app` alone.
#[cfg(target_os = "macos")]
pub fn app_tarball(app: &Path) -> Vec<u8> {
    let mut builder = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
    builder.append_dir_all("pile.app", app).unwrap();
    builder.into_inner().unwrap().finish().unwrap()
}

/// pile `current` installed as `dir`/Applications/pile.app (its marker "old"), and a server whose
/// `latest.json` names `version`, a `pile.app` signed alike (marker "new") signed for the release
/// with a throwaway key: the updater a release makes for that app (`Updater::new`), checking that
/// server and keeping its caches in `dir`/Library/Caches.
#[cfg(target_os = "macos")]
pub fn mac_release(dir: &Path, current: &str, version: &str) -> Updater {
    let app = dir.join("Applications/pile.app");
    mac_bundle(&app, "quest.pile", "old");
    let build = dir.join("build/pile.app");
    mac_bundle(&build, "quest.pile", "new");
    let tarball = app_tarball(&build);
    let key = Key::new();
    let name = "pile-macos-universal.app.tar.gz";
    let asset = key.asset(name, version, &tarball);
    let origin = serve(vec![
        (
            "/releases/latest.json".into(),
            manifest_json(version, &[("macos-universal", &asset)]),
        ),
        (format!("/download/{version}/{name}"), tarball),
    ]);
    let install =
        Install::detect_in("macos", &app.join("Contents/MacOS/pile"), None, false).unwrap();
    let caches = dir.join("Library/Caches/quest.pile");
    Updater {
        manifest_url: format!("{origin}/releases/latest.json"),
        public_key: key.public(),
        current: current.into(),
        key: install.asset_key(std::env::consts::ARCH).unwrap(),
        install,
        cache: caches.join("updates"),
        stamp: caches.join("last-check"),
    }
}
