//! `pile-server`: pile's own server on any machine (`docs/research/sync-server.md` §5.2).
//!
//! ```text
//! pile-server --folder /data [--listen 127.0.0.1:8080] [--url https://pile.example.net] [--setup] [--setup-file <path>]
//! pile-server --s3 [--listen …] [--url …] [--setup] [--setup-file <path>]
//! ```
//!
//! `--s3` reads `PILE_S3_ENDPOINT`, `PILE_S3_BUCKET`, `PILE_S3_KEY_ID`, `PILE_S3_SECRET` and
//! `PILE_S3_REGION` (default `auto`), and refuses a bucket that doesn't keep the first write of
//! a name. `--url` is where devices reach it (TLS from Caddy, Tailscale or Cloudflare Tunnel in
//! front); without it, the address it listens on, which pile takes in the clear only on this
//! machine or a Tailscale `*.ts.net` name.
//!
//! With no device yet, or with `--setup`, it makes a setup code, good for an hour: the first
//! device joins with it. The code is a device's way in, so it never goes where a log keeps it:
//! it's printed (with its QR code) only when the output is a terminal, and otherwise written to
//! a file only this user can read: `--setup-file`, or `<folder>/.pile-setup-code` (which the
//! server never lists or serves). `--s3` without a terminal needs `--setup-file`.

use std::io::{IsTerminal, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use pile_server_native::{Folder, Options, Running, S3};

const USAGE: &str =
    "usage: pile-server (--folder <dir> | --s3) [--listen <addr:port>] [--url <https://…>] [--setup] [--setup-file <path>]";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("pile-server: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let (mut folder, mut s3, mut listen, mut options) = (None, false, "127.0.0.1:8080".to_owned(), Options::default());
    let mut setup_file: Option<PathBuf> = None;
    while let Some(arg) = args.next() {
        let mut value = |what: &str| args.next().ok_or_else(|| format!("{what} needs a value\n{USAGE}"));
        match arg.as_str() {
            "--folder" => folder = Some(value("--folder")?),
            "--s3" => s3 = true,
            "--listen" => listen = value("--listen")?,
            "--url" => options.url = Some(value("--url")?),
            "--setup" => options.setup = true,
            "--setup-file" => setup_file = Some(value("--setup-file")?.into()),
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            other => return Err(format!("{other}?\n{USAGE}")),
        }
    }
    let terminal = std::io::stdout().is_terminal();
    let show = match (setup_file, &folder) {
        (Some(path), _) => Show::File(path),
        (None, _) if terminal => Show::Terminal,
        (None, Some(dir)) => Show::File(Path::new(dir).join(".pile-setup-code")),
        (None, None) => {
            return Err(format!(
                "--s3 without a terminal needs --setup-file <path>: a setup code is never printed where a log could keep it\n{USAGE}"
            ));
        }
    };
    let running = match (folder, s3) {
        (Some(dir), false) => {
            std::fs::create_dir_all(&dir).map_err(|e| format!("{dir}: {e}"))?;
            Running::spawn(&listen, Folder::new(dir), options)
        }
        (None, true) => {
            let var = |name: &str| std::env::var(name).map_err(|_| format!("--s3 needs {name}"));
            let region = std::env::var("PILE_S3_REGION").unwrap_or_else(|_| "auto".into());
            let bucket = S3::new(
                &var("PILE_S3_ENDPOINT")?,
                &region,
                &var("PILE_S3_BUCKET")?,
                &var("PILE_S3_KEY_ID")?,
                &var("PILE_S3_SECRET")?,
                rusty_s3::UrlStyle::Path,
            )
            .map_err(|e| e.to_string())?;
            Running::spawn(&listen, bucket, options)
        }
        _ => return Err(USAGE.into()),
    }
    .map_err(|e| e.to_string())?;
    let started = &running.started;
    for problem in &started.problems {
        eprintln!("pile-server: {problem}");
    }
    println!("pile's server is at {} (listening on {})", started.url, started.addr);
    if let Some(setup) = &started.setup {
        let code = setup.code();
        match &show {
            Show::Terminal => {
                println!("\nSetup code for the first device (works once, for an hour):\n\n{code}\n");
                if let Some((_, qr)) = pile_protocol::qr::terminal(&code) {
                    println!("{qr}");
                }
            }
            Show::File(path) => {
                write_private(path, &code).map_err(|e| format!("writing the setup code to {}: {e}", path.display()))?;
                println!("A setup code for the first device (works once, for an hour) is in {}, readable only by this user.", path.display());
            }
        }
        println!("On the first device: pile sync server setup   (paste the code when asked)");
    }
    // Serves until the process is stopped.
    loop {
        std::thread::park();
    }
}

/// Where the setup code goes.
enum Show {
    Terminal,
    File(PathBuf),
}

/// Writes `text` to a file only this user can read or write, whatever was there before.
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
    file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    writeln!(file, "{text}")?;
    file.sync_all()
}
