use tempfile::TempDir;

use super::*;
use crate::test_support::*;

#[test]
fn versions_compare_by_semver() {
    assert!(is_newer("0.1.0", "0.0.1").unwrap());
    assert!(is_newer("0.10.0", "0.9.9").unwrap());
    assert!(is_newer("v1.0.0", "0.99.0").unwrap());
    assert!(is_newer("0.2.0", "0.2.0-beta.1").unwrap());
    assert!(!is_newer("0.2.0-beta.1", "0.2.0").unwrap());
    assert!(!is_newer("0.1.0", "0.1.0").unwrap());
    assert!(!is_newer("0.0.9", "0.1.0").unwrap());
    assert!(matches!(
        is_newer("latest", "0.1.0"),
        Err(Error::Manifest(_))
    ));
}

#[test]
fn each_install_takes_its_own_asset() {
    let path = PathBuf::from("/x");
    let key = |install: Install, arch| install.asset_key(arch);
    for arch in ["aarch64", "x86_64"] {
        assert_eq!(
            key(Install::MacBundle(path.clone()), arch).as_deref(),
            Some("macos-universal")
        );
    }
    assert_eq!(
        key(Install::Binary(path.clone()), "x86_64").as_deref(),
        Some("linux-x86_64")
    );
    assert_eq!(
        key(Install::Binary(path.clone()), "aarch64").as_deref(),
        Some("linux-aarch64")
    );
    assert_eq!(
        key(Install::AppImage(path.clone()), "x86_64").as_deref(),
        Some("linux-x86_64-appimage")
    );
    assert_eq!(
        key(Install::AppImage(path), "aarch64").as_deref(),
        Some("linux-aarch64-appimage")
    );
    assert_eq!(
        key(Install::Installer, "x86_64").as_deref(),
        Some("windows-x64")
    );
    assert_eq!(
        key(Install::Installer, "aarch64").as_deref(),
        Some("windows-arm64")
    );
    assert_eq!(key(Install::Installer, "x86"), None);
}

#[test]
fn installs_are_recognised_by_how_releases_lay_them_out() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    let detect = |os, exe: &Path, appimage: Option<&Path>, forced| {
        Install::detect_in(os, exe, appimage, forced)
    };

    // macOS: only inside an app bundle, forced or not.
    let app = root.join("Applications/pile.app");
    let exe = app.join("Contents/MacOS/pile");
    assert_eq!(
        detect("macos", &exe, None, false),
        Some(Install::MacBundle(app))
    );
    let loose = root.join("target/release/pile");
    assert_eq!(detect("macos", &loose, None, false), None);
    assert_eq!(detect("macos", &loose, None, true), None);

    // Linux: an AppImage wins; else the tarball's layout; a loose binary only when forced.
    let appimage = root.join("pile-linux-x86_64.AppImage");
    fs::write(&appimage, b"").unwrap();
    assert_eq!(
        detect(
            "linux",
            &PathBuf::from("/tmp/.mount_x/usr/bin/pile"),
            Some(&appimage),
            false
        ),
        Some(Install::AppImage(appimage.clone()))
    );
    let missing = root.join("gone.AppImage");
    assert_eq!(detect("linux", &loose, Some(&missing), false), None);
    let prefix = root.join("pile-linux-x86_64");
    fs::create_dir_all(prefix.join("share/applications")).unwrap();
    fs::write(prefix.join("share/applications/quest.pile.desktop"), b"").unwrap();
    let bin = prefix.join("bin/pile");
    assert_eq!(
        detect("linux", &bin, None, false),
        Some(Install::Binary(bin.clone()))
    );
    assert_eq!(detect("linux", &loose, None, false), None);
    assert_eq!(
        detect("linux", &loose, None, true),
        Some(Install::Binary(loose.clone()))
    );

    // Windows: beside the installer's uninstaller.
    let programs = root.join("Programs/pile");
    fs::create_dir_all(&programs).unwrap();
    let exe = programs.join("pile.exe");
    assert_eq!(detect("windows", &exe, None, false), None);
    fs::write(programs.join("unins000.exe"), b"").unwrap();
    assert_eq!(
        detect("windows", &exe, None, false),
        Some(Install::Installer)
    );
    assert_eq!(
        detect("windows", &loose, None, true),
        Some(Install::Installer)
    );
}

#[test]
fn the_manifest_parses_as_the_contract_shows_it() {
    let json = br#"{
      "version": "0.1.0",
      "date": "2026-10-13T12:00:00Z",
      "notes": "markdown, short",
      "assets": {
        "macos-universal": {"name": "pile-macos-universal.app.tar.gz", "sha256": "ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12", "size": 1, "signature": "sig"},
        "linux-x86_64": {"name": "../pile", "sha256": "00", "size": 1, "signature": "sig"},
        "windows-x64": {"name": "pile-windows-x64-setup.exe", "sha256": "ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12", "size": 0, "signature": "sig"}
      }
    }"#;
    let manifest = Manifest::parse(json).unwrap();
    assert_eq!(manifest.version, "0.1.0");
    assert_eq!(manifest.notes.as_deref(), Some("markdown, short"));
    assert_eq!(
        manifest.asset("macos-universal").unwrap().name,
        "pile-macos-universal.app.tar.gz"
    );
    assert!(matches!(
        manifest.asset("linux-x86_64"),
        Err(Error::Manifest(_))
    ));
    assert!(matches!(
        manifest.asset("windows-x64"),
        Err(Error::Manifest(_))
    ));
    assert!(matches!(
        manifest.asset("windows-arm64"),
        Err(Error::NoAsset(_))
    ));

    assert!(matches!(
        Manifest::parse(br#"{"version": "soon", "assets": {}}"#),
        Err(Error::Manifest(_))
    ));
    assert!(matches!(
        Manifest::parse(b"<html>"),
        Err(Error::Manifest(_))
    ));
}

#[test]
fn only_the_signed_file_of_this_version_passes() {
    let key = Key::new();
    let public = PublicKey::from_base64(&key.public()).unwrap();
    let bytes = b"the new pile".as_slice();
    let asset = key.asset("pile-linux-x86_64.tar.gz", "0.2.0", bytes);
    let check = |bytes: &[u8], asset: &Asset, version: &str| {
        let mut out = Vec::new();
        let result = copy_verified(bytes, &mut out, asset, version, &public);
        if result.is_ok() {
            assert_eq!(out, bytes);
        }
        result
    };

    check(bytes, &asset, "0.2.0").unwrap();
    // A wrong or tampered file, the manifest's checksum unchanged.
    assert!(matches!(
        check(b"the old pile", &asset, "0.2.0"),
        Err(Error::Checksum)
    ));
    // The manifest's checksum changed to match tampered bytes: the signature still catches it.
    let tampered = b"the bad pile".as_slice();
    let forged = Asset {
        sha256: hex(&Sha256::digest(tampered)),
        ..asset.clone()
    };
    assert!(matches!(
        check(tampered, &forged, "0.2.0"),
        Err(Error::Signature(_))
    ));
    // Signed by someone else.
    let other = Key::new().asset("pile-linux-x86_64.tar.gz", "0.2.0", bytes);
    assert!(matches!(
        check(bytes, &other, "0.2.0"),
        Err(Error::Signature(_))
    ));
    // A real older release offered as a newer one.
    assert!(matches!(
        check(bytes, &asset, "0.3.0"),
        Err(Error::Signature(_))
    ));
    // Another platform's file under this one's name.
    let renamed = Asset {
        name: "pile-linux-aarch64.tar.gz".into(),
        ..asset.clone()
    };
    assert!(matches!(
        check(bytes, &renamed, "0.2.0"),
        Err(Error::Signature(_))
    ));
    // Longer or shorter than the manifest says.
    let longer = [bytes, b"!"].concat();
    assert!(matches!(check(&longer, &asset, "0.2.0"), Err(Error::Size)));
    assert!(matches!(
        check(&bytes[1..], &asset, "0.2.0"),
        Err(Error::Size)
    ));
    assert!(matches!(
        check(
            bytes,
            &Asset {
                signature: "junk".into(),
                ..asset
            },
            "0.2.0"
        ),
        Err(Error::Signature(_))
    ));
}

/// A Linux tarball install under a temp dir, updated from a local server.
struct LinuxSetup {
    dir: TempDir,
    bin: PathBuf,
    key: Key,
}

impl LinuxSetup {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let prefix = dir.path().join("pile-linux-x86_64");
        fs::create_dir_all(prefix.join("bin")).unwrap();
        fs::create_dir_all(prefix.join("share/applications")).unwrap();
        fs::write(prefix.join("share/applications/quest.pile.desktop"), b"").unwrap();
        let bin = prefix.join("bin/pile");
        fs::write(&bin, b"old pile").unwrap();
        Self {
            dir,
            bin,
            key: Key::new(),
        }
    }

    fn updater(&self, origin: &str) -> Updater {
        let install = Install::detect_in("linux", &self.bin, None, false).unwrap();
        Updater {
            manifest_url: format!("{origin}/releases/latest.json"),
            public_key: self.key.public(),
            current: "0.1.0".into(),
            key: install.asset_key("x86_64").unwrap(),
            install,
            cache: self.dir.path().join("cache"),
            stamp: self.dir.path().join("last-check"),
        }
    }

    fn tarball(&self) -> Vec<u8> {
        tar_gz(&[
            (
                "pile-linux-x86_64/share/applications/quest.pile.desktop",
                0o644,
                b"[Desktop Entry]",
            ),
            ("pile-linux-x86_64/bin/pile", 0o755, b"new pile"),
            ("pile-linux-x86_64/install.sh", 0o755, b"#!/bin/sh"),
        ])
    }
}

#[test]
fn a_newer_release_is_downloaded_verified_staged_and_applied() {
    let setup = LinuxSetup::new();
    let tarball = setup.tarball();
    let name = "pile-linux-x86_64.tar.gz";
    let asset = setup.key.asset(name, "0.2.0", &tarball);
    let origin = serve(vec![
        (
            "/releases/latest.json".into(),
            manifest_json("0.2.0", &[("linux-x86_64", &asset)]),
        ),
        (format!("/download/0.2.0/{name}"), tarball),
    ]);
    let updater = setup.updater(&origin);

    let Outcome::Ready {
        version,
        notes,
        staged,
    } = updater.check().unwrap()
    else {
        panic!("expected an update");
    };
    assert_eq!(version, "0.2.0");
    assert_eq!(notes.as_deref(), Some("Faster."));
    let new = setup.bin.with_file_name("pile.new");
    assert_eq!(
        staged,
        Staged::Replace {
            new: new.clone(),
            target: setup.bin.clone()
        }
    );
    assert_eq!(fs::read(&new).unwrap(), b"new pile");
    assert_eq!(
        fs::read(&setup.bin).unwrap(),
        b"old pile",
        "staging leaves pile alone"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&new).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }
    // The download is gone from the cache once staged.
    assert_eq!(fs::read_dir(&updater.cache).unwrap().count(), 0);

    assert_eq!(staged.apply().unwrap(), Some(setup.bin.clone()));
    assert_eq!(fs::read(&setup.bin).unwrap(), b"new pile");
    assert!(!new.exists());

    // The same release again is up to date.
    let current = Updater {
        current: "0.2.0".into(),
        ..updater
    };
    assert!(matches!(current.check().unwrap(), Outcome::UpToDate));
}

#[test]
fn a_corrupt_download_stages_nothing() {
    let setup = LinuxSetup::new();
    let tarball = setup.tarball();
    let name = "pile-linux-x86_64.tar.gz";
    let asset = setup.key.asset(name, "0.2.0", &tarball);
    let mut corrupt = tarball;
    let last = corrupt.len() - 1;
    corrupt[last] ^= 1;
    let origin = serve(vec![
        (
            "/releases/latest.json".into(),
            manifest_json("0.2.0", &[("linux-x86_64", &asset)]),
        ),
        (format!("/download/0.2.0/{name}"), corrupt),
    ]);
    let updater = setup.updater(&origin);
    assert!(matches!(updater.check(), Err(Error::Checksum)));
    assert!(!setup.bin.with_file_name("pile.new").exists());
    assert_eq!(
        fs::read_dir(&updater.cache).unwrap().count(),
        0,
        "no partial download left"
    );
    assert_eq!(fs::read(&setup.bin).unwrap(), b"old pile");
}

#[test]
fn a_release_without_this_platform_or_a_server_error_is_an_error() {
    let setup = LinuxSetup::new();
    let other = setup.key.asset("pile-linux-aarch64.tar.gz", "0.2.0", b"x");
    let origin = serve(vec![(
        "/releases/latest.json".into(),
        manifest_json("0.2.0", &[("linux-aarch64", &other)]),
    )]);
    assert!(matches!(
        setup.updater(&origin).check(),
        Err(Error::NoAsset(key)) if key == "linux-x86_64"
    ));
    let nothing = serve(Vec::new());
    assert!(matches!(
        setup.updater(&nothing).check(),
        Err(Error::Network(_))
    ));
}

#[test]
fn every_check_is_recorded_whatever_it_finds() {
    let setup = LinuxSetup::new();
    let updater = setup.updater(&serve(Vec::new()));
    assert_eq!(updater.last_check(), None);
    let before = SystemTime::now() - Duration::from_secs(1);
    assert!(updater.check().is_err());
    let checked = updater
        .last_check()
        .expect("a failed check is recorded too");
    assert!(checked >= before && checked <= SystemTime::now() + Duration::from_secs(1));
}

/// A pile in a folder it can't write to (a translocated app, a disk image, someone else's
/// folder) is sent to the download page, and nothing is downloaded.
#[cfg(unix)]
#[test]
fn a_pile_that_cant_replace_itself_is_sent_to_the_download_page() {
    use std::os::unix::fs::PermissionsExt;

    let setup = LinuxSetup::new();
    let tarball = setup.tarball();
    let name = "pile-linux-x86_64.tar.gz";
    let asset = setup.key.asset(name, "0.2.0", &tarball);
    let origin = serve(vec![
        (
            "/releases/latest.json".into(),
            manifest_json("0.2.0", &[("linux-x86_64", &asset)]),
        ),
        (format!("/download/0.2.0/{name}"), tarball),
    ]);
    let updater = setup.updater(&origin);
    let folder = setup.bin.parent().unwrap();
    fs::set_permissions(folder, fs::Permissions::from_mode(0o555)).unwrap();
    // As root every folder is writable: nothing to see.
    let writable = updater.install.writable();
    let outcome = (!writable).then(|| updater.check());
    fs::set_permissions(folder, fs::Permissions::from_mode(0o755)).unwrap();
    let Some(outcome) = outcome else {
        return;
    };
    assert!(matches!(
        outcome.unwrap(),
        Outcome::Manual { version, url } if version == "0.2.0" && url == format!("{origin}/")
    ));
    assert!(!setup.bin.with_file_name("pile.new").exists());
    assert!(!updater.cache.exists(), "nothing downloaded");
}

/// macOS: the new app and the old change places in one step, so there's a pile.app at every
/// moment of an update.
#[cfg(target_os = "macos")]
#[test]
fn the_new_app_and_the_old_change_places_in_one_step() {
    let dir = TempDir::new().unwrap();
    let app = dir.path().join("pile.app");
    let new = dir.path().join("pile.app.new");
    for (at, marker) in [(&app, "old"), (&new, "new")] {
        fs::create_dir_all(at).unwrap();
        fs::write(at.join("marker"), marker).unwrap();
    }
    install::swap(&new, &app).unwrap();
    assert_eq!(fs::read_to_string(app.join("marker")).unwrap(), "new");
    assert_eq!(fs::read_to_string(new.join("marker")).unwrap(), "old");
    assert!(install::swap(&new, &dir.path().join("gone.app")).is_err());
}

#[test]
fn clean_up_removes_what_an_earlier_run_left() {
    let setup = LinuxSetup::new();
    let install = Install::Binary(setup.bin.clone());
    let cache = setup.dir.path().join("cache");
    fs::create_dir_all(&cache).unwrap();
    fs::write(cache.join("pile-linux-x86_64.tar.gz.part"), b"").unwrap();
    let new = setup.bin.with_file_name("pile.new");
    let unpacking = setup.bin.with_file_name(".pile-update-123");
    fs::write(&new, b"").unwrap();
    fs::create_dir(&unpacking).unwrap();
    let stamp = setup.dir.path().join("last-check");
    fs::write(&stamp, b"").unwrap();
    install.clean_up(&cache);
    assert!(!new.exists() && !unpacking.exists() && !cache.exists());
    assert!(stamp.exists(), "when it last checked stays");
    assert_eq!(fs::read(&setup.bin).unwrap(), b"old pile");
}

#[test]
fn origin_is_scheme_and_host() {
    assert_eq!(
        origin("https://pile.quest/releases/latest.json"),
        "https://pile.quest"
    );
    assert_eq!(
        origin("http://127.0.0.1:8080/releases/latest.json"),
        "http://127.0.0.1:8080"
    );
    assert_eq!(origin("https://pile.quest"), "https://pile.quest");
}

/// macOS: a bundle signed like this one is staged beside it and swapped in; one signed by
/// someone else isn't.
#[cfg(target_os = "macos")]
#[test]
fn a_mac_bundle_is_staged_and_swapped_when_signed_alike() {
    let dir = TempDir::new().unwrap();
    let apps = dir.path().join("Applications");
    let app = apps.join("pile.app");
    mac_bundle(&app, "quest.pile", "old");
    let install =
        Install::detect_in("macos", &app.join("Contents/MacOS/pile"), None, false).unwrap();
    assert!(install.writable());

    let build = dir.path().join("build");
    mac_bundle(&build.join("pile.app"), "quest.pile", "new");
    let download = dir.path().join("pile-macos-universal.app.tar.gz");
    fs::write(&download, app_tarball(&build.join("pile.app"))).unwrap();
    let staged = install.stage(&download).unwrap();
    let new = apps.join("pile.app.new");
    assert_eq!(
        staged,
        Staged::MacBundle {
            new: new.clone(),
            app: app.clone()
        }
    );
    assert_eq!(
        fs::read_to_string(app.join("Contents/Resources/marker")).unwrap(),
        "old"
    );
    let leftovers: Vec<_> = fs::read_dir(&apps)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(
        leftovers.len(),
        2,
        "only pile.app and pile.app.new: {leftovers:?}"
    );

    assert_eq!(staged.apply().unwrap(), Some(app.clone()));
    assert_eq!(
        fs::read_to_string(app.join("Contents/Resources/marker")).unwrap(),
        "new"
    );
    assert!(!new.exists() && !apps.join("pile.app.old").exists());

    // Signed as another app: refused, nothing staged.
    let impostor = dir.path().join("impostor");
    mac_bundle(&impostor.join("pile.app"), "com.example.pile", "bad");
    fs::write(&download, app_tarball(&impostor.join("pile.app"))).unwrap();
    assert!(matches!(install.stage(&download), Err(Error::CodeSign(_))));
    assert!(!new.exists());

    // Altered after signing: refused.
    fs::write(build.join("pile.app/Contents/Resources/marker"), "altered").unwrap();
    fs::write(&download, app_tarball(&build.join("pile.app"))).unwrap();
    assert!(matches!(install.stage(&download), Err(Error::CodeSign(_))));
    assert_eq!(fs::read_dir(&apps).unwrap().count(), 1);
}

/// macOS end to end, as pile runs a check: the manifest on a server names a newer release, whose
/// `pile-macos-universal.app.tar.gz` is downloaded, checked against its SHA-256 and its minisign
/// signature, unpacked, its code signature compared with this app's, and staged beside it; applying
/// it swaps the new app in, still validly signed.
#[cfg(target_os = "macos")]
#[test]
fn a_mac_release_is_downloaded_verified_staged_and_applied() {
    use std::os::unix::fs::PermissionsExt;

    let dir = TempDir::new().unwrap();
    let updater = mac_release(dir.path(), "0.1.0", "0.2.0");
    let apps = dir.path().join("Applications");
    let app = apps.join("pile.app");

    let Outcome::Ready {
        version, staged, ..
    } = updater.check().unwrap()
    else {
        panic!("expected an update");
    };
    assert_eq!(version, "0.2.0");
    let new = apps.join("pile.app.new");
    assert_eq!(
        staged,
        Staged::MacBundle {
            new: new.clone(),
            app: app.clone()
        }
    );
    assert_eq!(
        fs::read_to_string(new.join("Contents/Resources/marker")).unwrap(),
        "new"
    );
    let mode = fs::metadata(new.join("Contents/MacOS/pile"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o111, 0o111, "the binary is still executable");
    assert_eq!(
        fs::read_to_string(app.join("Contents/Resources/marker")).unwrap(),
        "old",
        "staging leaves pile alone"
    );
    assert_eq!(
        fs::read_dir(&updater.cache).unwrap().count(),
        0,
        "the download is gone once staged"
    );
    assert!(updater.last_check().is_some());

    assert_eq!(staged.apply().unwrap(), Some(app.clone()));
    assert_eq!(
        fs::read_to_string(app.join("Contents/Resources/marker")).unwrap(),
        "new"
    );
    assert_eq!(
        fs::read_dir(&apps).unwrap().count(),
        1,
        "only pile.app is left"
    );
    let verified = std::process::Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&app)
        .output()
        .unwrap();
    assert!(verified.status.success(), "{verified:?}");

    // The same release, signed with another key: refused before anything is unpacked.
    let updater = Updater {
        public_key: Key::new().public(),
        ..updater
    };
    assert!(matches!(updater.check(), Err(Error::Signature(_))));
    assert!(!new.exists());
}
