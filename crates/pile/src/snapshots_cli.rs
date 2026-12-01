//! `pile snapshots`, `pile backup` and `pile restore`: the pile's snapshots from a terminal
//! (`pile_core::backup`). The folder is the one in `.pile/settings.json` unless one is given:
//! `--from` reads from another, which is how a lost pile is restored on a new Mac.

use std::path::PathBuf;
use std::time::Instant;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use pile_core::PileDir;
use pile_core::backup;

use crate::settings::Settings;

pub const SNAPSHOTS: &str = "usage: pile snapshots [--from DIR]";
pub const BACKUP: &str = "usage: pile backup [--to DIR]";
pub const RESTORE: &str = "usage: pile restore <name|latest> --to DIR [--from DIR] [PATH...]\n\
Restores into DIR, which must not exist or be empty; PATHs (files or folders in the pile) limit it.";

enum Command {
    List {
        from: Option<PathBuf>,
    },
    Backup {
        to: Option<PathBuf>,
    },
    Restore {
        name: String,
        to: PathBuf,
        from: Option<PathBuf>,
        paths: Vec<String>,
    },
}

/// `command` is `snapshots`, `backup` or `restore`; `args` follow it. Exits 2 on a usage error,
/// 1 if the command fails.
pub fn run(command: &str, args: &[String]) -> i32 {
    let parsed = match command {
        "snapshots" => parse_list(args).ok_or(SNAPSHOTS),
        "backup" => parse_backup(args).ok_or(BACKUP),
        _ => parse_restore(args).ok_or(RESTORE),
    };
    match parsed {
        Ok(command) => match execute(command) {
            Ok(()) => 0,
            Err(message) => {
                eprintln!("pile: {message}");
                1
            }
        },
        Err(usage) => {
            eprintln!("{usage}");
            2
        }
    }
}

fn parse_list(args: &[String]) -> Option<Command> {
    match args {
        [] => Some(Command::List { from: None }),
        [flag, dir] if flag == "--from" => Some(Command::List {
            from: Some(dir.into()),
        }),
        _ => None,
    }
}

fn parse_backup(args: &[String]) -> Option<Command> {
    match args {
        [] => Some(Command::Backup { to: None }),
        [flag, dir] if flag == "--to" => Some(Command::Backup {
            to: Some(dir.into()),
        }),
        _ => None,
    }
}

fn parse_restore(args: &[String]) -> Option<Command> {
    let mut name = None;
    let mut to = None;
    let mut from = None;
    let mut paths = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--to" => to = Some(PathBuf::from(args.next()?)),
            "--from" => from = Some(PathBuf::from(args.next()?)),
            flag if flag.starts_with("--") => return None,
            _ if name.is_none() => name = Some(arg.clone()),
            _ => paths.push(arg.clone()),
        }
    }
    Some(Command::Restore {
        name: name?,
        to: to?,
        from,
        paths,
    })
}

fn execute(command: Command) -> Result<(), String> {
    let pile = PileDir::from_env().map_err(|e| e.to_string())?;
    match command {
        Command::List { from } => {
            let folder = folder(&pile, from, "--from")?;
            let infos = backup::list(pile.root(), &folder).map_err(|e| e.to_string())?;
            if infos.is_empty() {
                println!(
                    "no snapshots of {} in {}",
                    pile.root().display(),
                    folder.display()
                );
            }
            for info in infos {
                println!(
                    "{:<18}  {}  {:>6} files  {:>9}",
                    info.name,
                    local(info.created),
                    info.files,
                    size(info.bytes)
                );
            }
        }
        Command::Backup { to } => {
            let folder = folder(&pile, to, "--to")?;
            let start = Instant::now();
            let outcome = backup::snapshot(pile.root(), &folder, Timestamp::now())
                .map_err(|e| e.to_string())?;
            let took = start.elapsed().as_secs_f64();
            let files = format!("{} files, {}", outcome.files, size(outcome.bytes));
            match outcome.snapshot {
                Some(name) => println!(
                    "snapshot {name}: {files}; {} read, {} new objects ({}) in {took:.2} s",
                    outcome.hashed,
                    outcome.new_objects,
                    size(outcome.new_bytes)
                ),
                None => println!(
                    "nothing changed since the last snapshot: {files}; {} read in {took:.2} s",
                    outcome.hashed
                ),
            }
        }
        Command::Restore {
            name,
            to,
            from,
            paths,
        } => {
            let folder = folder(&pile, from, "--from")?;
            let restored = backup::restore(pile.root(), &folder, &name, &to, &paths)
                .map_err(|e| e.to_string())?;
            println!(
                "restored {} files ({}) from {} into {}",
                restored.files,
                size(restored.bytes),
                restored.snapshot,
                to.display()
            );
        }
    }
    Ok(())
}

/// The folder given, else the one in the settings.
fn folder(pile: &PileDir, given: Option<PathBuf>, flag: &str) -> Result<PathBuf, String> {
    given
        .or_else(|| Settings::load(pile).backup.map(|b| b.folder))
        .ok_or_else(|| {
            format!("no backup folder: choose one in pile → Backup Folder…, or pass {flag} DIR")
        })
}

fn local(at: Timestamp) -> String {
    at.to_zoned(TimeZone::system())
        .strftime("%Y-%m-%d %H:%M:%S")
        .to_string()
}

/// Bytes in decimal units, as Finder shows them.
fn size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1000.0;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}
