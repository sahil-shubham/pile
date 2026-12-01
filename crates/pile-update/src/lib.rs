//! In-app updates without GPUI: is there a newer pile on pile.quest, fetch it, prove it's ours and
//! stage it beside this one. The app's side (when to check, the menu, the notice, Settings,
//! installing as pile quits) is `crates/pile/src/update.rs`; where this pile is installed and how a
//! new one takes its place is [`install`].
//!
//! Which builds check: a release ([`RELEASE`]), installed the way releases install
//! ([`Install::detect`]). Any other build in an app bundle checks only when `PILE_UPDATE_URL`
//! points it at a server of its own, for testing.
//!
//! Privacy: a check is one plain GET of `latest.json` with no identifiers, cookies or query; the
//! only header that says anything is `User-Agent: pile/<version>`. Fetching an update is one more
//! GET of the file.
//!
//! Trust: nothing is staged unless its SHA-256 matches the manifest AND its minisign signature
//! verifies against [`PUBLIC_KEY`] with the trusted comment `pile <version> <file name>`. The
//! manifest itself isn't signed; that comment ties each signature to its version and file, so an
//! old signed file can't be served as a new one.

pub mod install;

use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use minisign_verify::{PublicKey, Signature};
use serde::Deserialize;
use sha2::{Digest, Sha256};

pub use install::{Install, Staged};

/// The release key's public half (minisign, Ed25519). CI signs every asset with the secret half
/// (secret `PILE_MINISIGN_KEY`): `minisign -S -s key -m <file> -t "pile <version> <file name>"`.
pub const PUBLIC_KEY: &str = "RWQPm+ho4qt2cmnit/PdJENBmVS9JW8cyJR47wOSsvFdrXYkjT78iWu2";
pub const MANIFEST_URL: &str = "https://pile.quest/releases/latest.json";
/// This build's version (the workspace's).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The commit this build was made from, when `build.rs` knew it: a release-profile build's.
pub const COMMIT: Option<&str> = match option_env!("PILE_COMMIT") {
    Some(commit) if !commit.is_empty() => Some(commit),
    _ => None,
};
/// Whether this build is a release: built with `PILE_RELEASE` set, as the release workflow builds
/// (`scripts/dist-macos.sh`). Only a release checks pile.quest by itself.
pub const RELEASE: bool = matches!(option_env!("PILE_RELEASE"), Some(value) if !value.is_empty());

const MAX_MANIFEST: u64 = 1 << 20;
/// No pile is anywhere near this; a manifest claiming more is wrong.
const MAX_ASSET: u64 = 512 << 20;

/// `latest.json`, or `PILE_UPDATE_URL` instead (for testing).
pub fn manifest_url() -> String {
    std::env::var("PILE_UPDATE_URL").unwrap_or_else(|_| MANIFEST_URL.into())
}

#[derive(Debug)]
pub enum Error {
    /// pile.quest couldn't be reached, or answered with an error.
    Network(String),
    /// `latest.json` isn't what pile expects.
    Manifest(String),
    /// The release has no file for this platform (the asset key).
    NoAsset(String),
    /// The download isn't the size the manifest says.
    Size,
    Checksum,
    Signature(String),
    /// macOS: the new pile.app isn't validly signed, or not by whoever signed this one.
    CodeSign(String),
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network(error) => write!(f, "couldn't reach pile.quest: {error}"),
            Self::Manifest(error) => write!(f, "the release information is invalid: {error}"),
            Self::NoAsset(key) => write!(f, "the release has nothing for this platform ({key})"),
            Self::Size => write!(f, "the download isn't the size it should be"),
            Self::Checksum => write!(f, "the download is corrupt (SHA-256 mismatch)"),
            Self::Signature(error) => write!(f, "the download isn't signed by pile: {error}"),
            Self::CodeSign(error) => {
                write!(f, "the new pile.app isn't signed like this one: {error}")
            }
            Self::Io(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<ureq::Error> for Error {
    fn from(error: ureq::Error) -> Self {
        Self::Network(error.to_string())
    }
}

/// `latest.json`: the newest release and its files by asset key (`macos-universal`,
/// `linux-x86_64-appimage`, `windows-x64`…).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    pub assets: BTreeMap<String, Asset>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Asset {
    /// The file name, also its name under `/download/<version>/`.
    pub name: String,
    /// Lowercase or uppercase hex.
    pub sha256: String,
    pub size: u64,
    /// The `.minisig` file's contents.
    pub signature: String,
}

impl Manifest {
    pub fn parse(json: &[u8]) -> Result<Self, Error> {
        let manifest: Self =
            serde_json::from_slice(json).map_err(|error| Error::Manifest(error.to_string()))?;
        parse_version(&manifest.version)?;
        Ok(manifest)
    }

    /// The file for `key`, checked to be one pile could download: other platforms' entries aren't
    /// this pile's business.
    pub fn asset(&self, key: &str) -> Result<&Asset, Error> {
        let asset = self
            .assets
            .get(key)
            .ok_or_else(|| Error::NoAsset(key.into()))?;
        let name = &asset.name;
        if name.is_empty()
            || name.len() > 255
            || name.starts_with('.')
            || name.contains(['/', '\\', ':'])
        {
            return Err(Error::Manifest(format!("{key}: bad file name {name:?}")));
        }
        if asset.sha256.len() != 64 || !asset.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::Manifest(format!("{key}: bad sha256")));
        }
        if asset.size == 0 || asset.size > MAX_ASSET {
            return Err(Error::Manifest(format!("{key}: bad size {}", asset.size)));
        }
        Ok(asset)
    }
}

fn parse_version(version: &str) -> Result<semver::Version, Error> {
    semver::Version::parse(version.strip_prefix('v').unwrap_or(version))
        .map_err(|error| Error::Manifest(format!("version {version:?}: {error}")))
}

/// Whether `latest` is newer than `current`, by semver (a release is newer than its
/// pre-releases).
pub fn is_newer(latest: &str, current: &str) -> Result<bool, Error> {
    Ok(parse_version(latest)? > parse_version(current)?)
}

/// What a check found.
#[derive(Debug)]
pub enum Outcome {
    UpToDate,
    /// Newer, downloaded, verified and staged: [`Staged::apply`] puts it in place.
    Ready {
        version: String,
        notes: Option<String>,
        staged: Staged,
    },
    /// Newer, but this pile can't replace itself (a read-only place, a translocated or mounted
    /// app): the page to download it from by hand, pile.quest's.
    Manual {
        version: String,
        url: String,
    },
}

/// One update check and what it needs to know; [`Updater::new`] fills it in for this build.
#[derive(Clone, Debug)]
pub struct Updater {
    pub manifest_url: String,
    /// Base64, as in a minisign `.pub` file's second line.
    pub public_key: String,
    pub current: String,
    pub install: Install,
    /// The asset this pile installs ([`Install::asset_key`]).
    pub key: String,
    /// Downloads land here.
    pub cache: PathBuf,
    /// A file whose modification time says when this install last checked ([`Updater::last_check`]):
    /// beside the cache, which clean-up empties.
    pub stamp: PathBuf,
}

impl Updater {
    /// For this build, or `None` when it doesn't update itself: not a release, or a copy not
    /// installed the way releases install (see [`Install::detect`]).
    pub fn new() -> Option<Self> {
        let install = Install::detect()?;
        let cache = install::cache_dir()?;
        Some(Self {
            manifest_url: manifest_url(),
            public_key: PUBLIC_KEY.into(),
            current: VERSION.into(),
            key: install.asset_key(std::env::consts::ARCH)?,
            install,
            stamp: cache.with_file_name("last-check"),
            cache,
        })
    }

    /// When this install last checked, in this run of pile or an earlier one: `None` if never, or
    /// since the system emptied its caches.
    pub fn last_check(&self) -> Option<SystemTime> {
        fs::metadata(&self.stamp)
            .and_then(|meta| meta.modified())
            .ok()
    }

    /// Fetches the manifest and, if there's a newer pile this one can install, downloads, verifies
    /// and stages it. Records that it checked ([`Updater::last_check`]), whatever it finds.
    /// Blocks: run it off the UI thread.
    pub fn check(&self) -> Result<Outcome, Error> {
        self.record_check();
        let agent = agent(&self.manifest_url);
        let manifest = fetch_manifest(&agent, &self.manifest_url)?;
        if !is_newer(&manifest.version, &self.current)? {
            return Ok(Outcome::UpToDate);
        }
        let version = manifest.version.clone();
        let asset = manifest.asset(&self.key)?;
        let origin = origin(&self.manifest_url);
        if !self.install.writable() {
            return Ok(Outcome::Manual {
                version,
                url: format!("{origin}/"),
            });
        }
        let key = PublicKey::from_base64(&self.public_key)
            .map_err(|error| Error::Signature(format!("public key: {error}")))?;
        fs::create_dir_all(&self.cache)?;
        let file = self.cache.join(&asset.name);
        download(
            &agent,
            &format!("{origin}/download/{version}/{}", asset.name),
            asset,
            &version,
            &key,
            &file,
        )?;
        let staged = self.install.stage(&file);
        // The installer runs from the cache; everything else has been copied out of it.
        if !matches!(staged, Ok(Staged::Installer { .. })) {
            let _ = fs::remove_file(&file);
        }
        Ok(Outcome::Ready {
            version,
            notes: manifest.notes,
            staged: staged?,
        })
    }

    /// Marks the stamp with the time now. A cache pile can't write to only means the next run
    /// checks sooner.
    fn record_check(&self) {
        if let Some(dir) = self.stamp.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(stamp) = File::create(&self.stamp) {
            let _ = stamp.set_modified(SystemTime::now());
        }
    }
}

/// The platform's TLS and trust store, as pile-agent uses. HTTPS only, unless a test points
/// `PILE_UPDATE_URL` at a local `http://` server.
fn agent(url: &str) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(url.starts_with("https://"))
        .user_agent(format!("pile/{VERSION}"))
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(15 * 60)))
        .build()
        .into()
}

fn fetch_manifest(agent: &ureq::Agent, url: &str) -> Result<Manifest, Error> {
    let json = agent
        .get(url)
        .call()?
        .into_body()
        .into_with_config()
        .limit(MAX_MANIFEST)
        .read_to_vec()?;
    Manifest::parse(&json)
}

/// `https://pile.quest` from `https://pile.quest/releases/latest.json`.
fn origin(url: &str) -> &str {
    let host = url.find("://").map_or(0, |at| at + 3);
    url[host..].find('/').map_or(url, |end| &url[..host + end])
}

/// Downloads `asset` of `version` from `url` to `dest`, checking it as the bytes arrive. Leaves
/// nothing at `dest` unless it passes.
fn download(
    agent: &ureq::Agent,
    url: &str,
    asset: &Asset,
    version: &str,
    key: &PublicKey,
    dest: &Path,
) -> Result<(), Error> {
    let part = dest.with_extension("part");
    let result = (|| {
        let body = agent.get(url).call()?.into_body().into_reader();
        let mut out = File::create(&part)?;
        copy_verified(body, &mut out, asset, version, key)?;
        out.sync_all()?;
        drop(out);
        fs::rename(&part, dest)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

/// Copies `from` into `to`, checking on the way that it's the manifest's size, has its SHA-256,
/// and carries a signature by `key` whose trusted comment names this version and file.
fn copy_verified(
    from: impl Read,
    mut to: impl Write,
    asset: &Asset,
    version: &str,
    key: &PublicKey,
) -> Result<(), Error> {
    let signature =
        Signature::decode(&asset.signature).map_err(|error| Error::Signature(error.to_string()))?;
    let expected = format!("pile {version} {}", asset.name);
    if signature.trusted_comment() != expected {
        return Err(Error::Signature(format!(
            "it's for “{}”, not “{expected}”",
            signature.trusted_comment()
        )));
    }
    let mut verifier = key
        .verify_stream(&signature)
        .map_err(|error| Error::Signature(error.to_string()))?;
    let mut from = from.take(asset.size + 1);
    let mut sha = Sha256::new();
    let mut buf = vec![0; 1 << 16];
    let mut size = 0;
    loop {
        let n = from.read(&mut buf)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        sha.update(&buf[..n]);
        verifier.update(&buf[..n]);
        to.write_all(&buf[..n])?;
    }
    if size != asset.size {
        return Err(Error::Size);
    }
    let hex: String = sha.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if !hex.eq_ignore_ascii_case(&asset.sha256) {
        return Err(Error::Checksum);
    }
    verifier
        .finalize()
        .map_err(|error| Error::Signature(error.to_string()))
}

#[cfg(any(test, feature = "test-support"))]
pub mod test_support;

#[cfg(test)]
mod tests;
