//! `pile history <path> [--timeline | --seq N | --at TIME]`: read a document's edit log.

use std::path::{Path, PathBuf};

use jiff::Timestamp;
use jiff::civil::{DateTime, Time};
use jiff::tz::TimeZone;
use pile_core::PileDir;
use pile_core::doc::doc_id;
use pile_core::log::{Record, Target, history, state_at};
use pile_core::page::Page;

pub const USAGE: &str = "usage: pile history <path> [--timeline | --seq N | --at TIME]\n\
TIME is RFC 3339 (2026-10-08T14:00:00+05:30), a local date-time (2026-10-08T14:00) or a local time today (14:00).";

pub fn run(args: &[String]) -> i32 {
    match parse(args).and_then(|(path, mode)| execute(&path, mode)) {
        Ok(()) => 0,
        Err(message) => {
            eprintln!("{message}");
            2
        }
    }
}

enum Mode {
    Timeline,
    At(Target),
}

fn parse(args: &[String]) -> Result<(PathBuf, Mode), String> {
    let mut path = None;
    let mut mode = Mode::Timeline;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--timeline" => mode = Mode::Timeline,
            "--seq" => {
                let n = args.next().and_then(|v| v.parse().ok()).ok_or(USAGE)?;
                mode = Mode::At(Target::Seq(n));
            }
            "--at" => {
                let value = args.next().ok_or(USAGE)?;
                mode = Mode::At(Target::Time(parse_time(value).ok_or(USAGE)?));
            }
            other if path.is_none() && !other.starts_with("--") => {
                path = Some(PathBuf::from(other))
            }
            _ => return Err(USAGE.into()),
        }
    }
    Ok((path.ok_or(USAGE)?, mode))
}

fn parse_time(value: &str) -> Option<Timestamp> {
    let tz = TimeZone::system();
    if let Ok(ts) = value.parse::<Timestamp>() {
        return Some(ts);
    }
    if let Ok(dt) = value.parse::<DateTime>() {
        return dt.to_zoned(tz).ok().map(|z| z.timestamp());
    }
    let time: Time = value.parse().ok()?;
    let today = Timestamp::now().to_zoned(tz.clone()).date();
    today
        .to_datetime(time)
        .to_zoned(tz)
        .ok()
        .map(|z| z.timestamp())
}

fn execute(path: &Path, mode: Mode) -> Result<(), String> {
    let pile = PileDir::from_env().map_err(|e| e.to_string())?;
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let private = pile.private();
    let id = doc_id(&Page::parse(&text), &path, &pile);
    match mode {
        Mode::At(target) => {
            match state_at(&private, pile.writer(), &id, target).map_err(|e| e.to_string())? {
                Some((_, text)) => print!("{text}"),
                None => return Err("no history at that point".into()),
            }
        }
        Mode::Timeline => {
            let records = history(&private, pile.writer(), &id).map_err(|e| e.to_string())?;
            if records.is_empty() {
                return Err(format!("no history for {}", path.display()));
            }
            for record in records {
                println!("{}", line(&record));
            }
        }
    }
    Ok(())
}

fn line(record: &Record) -> String {
    match record {
        Record::Snap { s, t, len, why, .. } => {
            format!("{t}  s={s:<6} snap   {why:?} ({len} bytes)")
        }
        Record::Edit { s, t, src, ops, .. } => {
            let added: usize = ops.iter().map(|op| op.text.len()).sum();
            let removed: usize = ops.iter().map(|op| op.to - op.from).sum();
            format!(
                "{t}  s={s:<6} {:<6} +{added} -{removed}",
                format!("{src:?}").to_lowercase()
            )
        }
        Record::Merge { s, t, v, ops, .. } => {
            let added: usize = ops.iter().map(|op| op.text.len()).sum();
            let removed: usize = ops.iter().map(|op| op.to - op.from).sum();
            let writers: std::collections::BTreeSet<&str> =
                v.iter().map(|(w, _)| w.as_str()).collect();
            format!(
                "{t}  s={s:<6} merged +{added} -{removed} from {}",
                writers.into_iter().collect::<Vec<_>>().join(", ")
            )
        }
        Record::Save { s, t, by, .. } => format!("{t}  s={s:<6} saved  by {by:?}"),
        Record::Open { s, t, .. } => format!("{t}  s={s:<6} opened"),
        Record::Close { s, t, .. } => format!("{t}  s={s:<6} closed"),
        Record::Move { s, t, from, .. } => format!("{t}  s={s:<6} moved  from {from}"),
    }
}
