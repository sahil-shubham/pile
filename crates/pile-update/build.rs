//! `PILE_COMMIT` for `pile_update::COMMIT`: the commit a release-profile build was made from, as
//! `pile <version> (<commit>)` says it in Settings and About. The environment's `PILE_COMMIT` when
//! it's set, else git's short name for HEAD; nothing outside a git checkout, nor in a dev build,
//! which would otherwise build pile again each time HEAD moves.

use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=PILE_COMMIT");
    // Set: `option_env!` reads it from the environment as it is.
    if std::env::var_os("PILE_COMMIT").is_some_and(|commit| !commit.is_empty())
        || std::env::var("PROFILE").as_deref() != Ok("release")
    {
        return;
    }
    let Some(commit) = git(&["rev-parse", "--short", "HEAD"]) else {
        return;
    };
    // Again once HEAD moves: a commit, a checkout or a reset writes HEAD's log, a checkout HEAD.
    for name in ["HEAD", "logs/HEAD"] {
        if let Some(path) = git(&["rev-parse", "--path-format=absolute", "--git-path", name])
            && Path::new(&path).exists()
        {
            println!("cargo:rerun-if-changed={path}");
        }
    }
    println!("cargo:rustc-env=PILE_COMMIT={commit}");
}

/// What `git <args>` prints, trimmed, if it succeeds and prints something.
fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    let text = text.trim();
    (output.status.success() && !text.is_empty()).then(|| text.to_owned())
}
