//! What it costs to run pile, measured from inside: launch phases, memory footprint, CPU.
//!
//! Records go to `.pile/perf.jsonl`, one JSON object per line. Nothing leaves the machine.

use std::fs::OpenOptions;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use crate::time::{now, stamp};

/// Named moments in this launch, in order. `mark` is cheap (one lock, one push) and is meant to be
/// called a handful of times on the way to the first frame.
static MARKS: parking_lot::Mutex<Vec<(&'static str, SystemTime)>> =
    parking_lot::Mutex::new(Vec::new());

/// Records that the launch reached `label` now.
pub fn mark(label: &'static str) {
    let at = SystemTime::now();
    MARKS.lock().push((label, at));
}

fn take_marks() -> Vec<(&'static str, SystemTime)> {
    std::mem::take(&mut *MARKS.lock())
}

/// Process counters at one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    /// What Activity Monitor calls "Memory": the process's physical footprint.
    pub footprint: u64,
    pub resident: u64,
    /// User + system CPU time since the process started.
    pub cpu: Duration,
}

/// Counters for this process. `None` where the platform doesn't provide them.
pub fn usage() -> Option<Usage> {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        let mut info: libc::rusage_info_v2 = unsafe { std::mem::zeroed() };
        // SAFETY: the buffer is a correctly sized rusage_info_v2 for flavor RUSAGE_INFO_V2.
        let rc = unsafe {
            libc::proc_pid_rusage(
                libc::getpid(),
                libc::RUSAGE_INFO_V2,
                (&raw mut info).cast::<libc::rusage_info_t>(),
            )
        };
        if rc != 0 {
            return None;
        }
        Some(Usage {
            footprint: info.ri_phys_footprint,
            resident: info.ri_resident_size,
            cpu: cpu_time(),
        })
    }
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    None
}

/// User + system CPU time of this process.
#[cfg(any(target_os = "macos", target_os = "ios"))]
fn cpu_time() -> Duration {
    let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: plain out-parameter.
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut ru) } != 0 {
        return Duration::ZERO;
    }
    let tv = |t: libc::timeval| Duration::new(t.tv_sec as u64, t.tv_usec as u32 * 1_000);
    tv(ru.ru_utime) + tv(ru.ru_stime)
}

/// When the kernel started this process (before the dynamic loader and `main`).
pub fn process_start() -> Option<SystemTime> {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
        // SAFETY: the buffer is a correctly sized proc_bsdinfo for PROC_PIDTBSDINFO.
        let got = unsafe {
            libc::proc_pidinfo(
                libc::getpid(),
                libc::PROC_PIDTBSDINFO,
                0,
                (&raw mut info).cast(),
                size,
            )
        };
        if got != size {
            return None;
        }
        Some(
            SystemTime::UNIX_EPOCH
                + Duration::new(info.pbi_start_tvsec, info.pbi_start_tvusec as u32 * 1_000),
        )
    }
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    None
}

fn ms(d: Duration) -> f64 {
    (d.as_secs_f64() * 1_000.0 * 10.0).round() / 10.0
}

fn mb(bytes: u64) -> f64 {
    (bytes as f64 / (1024.0 * 1024.0) * 10.0).round() / 10.0
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "k", rename_all = "lowercase")]
pub enum PerfRecord {
    /// One launch: when the page was first on screen, and when it first accepted typing.
    Launch {
        t: String,
        version: String,
        /// When the kernel started the process, in ms since the Unix epoch, to line up with
        /// whatever asked for the launch (a click, `open`).
        #[serde(default)]
        exec_at_ms: Option<f64>,
        /// Kernel exec to `main` (loader, static init).
        exec_to_main_ms: Option<f64>,
        /// `main` to the first frame with the page.
        main_to_frame_ms: f64,
        exec_to_frame_ms: Option<f64>,
        /// Exec to the moment typing works: the headline launch number.
        exec_to_typeable_ms: Option<f64>,
        /// How "typeable" was established: `keystroke` (a synthetic key reached the page and was
        /// painted; bench mode) or `focus` (the window was active with the caret in the page).
        typeable_by: Option<String>,
        footprint_mb: Option<f64>,
        /// Every `mark` of this launch: (label, ms since exec, or since `main` when exec is
        /// unknown), in order. Consecutive differences are the phases.
        #[serde(default)]
        marks: Vec<(String, f64)>,
    },
    /// Periodic cost of staying open.
    Sample {
        t: String,
        uptime_s: u64,
        footprint_mb: f64,
        resident_mb: f64,
        /// Average CPU since the previous sample, as a percentage of one core.
        cpu_pct: f64,
    },
}

/// Appends perf records for this process and computes CPU deltas between samples.
pub struct PerfLog {
    path: PathBuf,
    main_at: SystemTime,
    last: Option<(SystemTime, Duration)>,
}

impl PerfLog {
    /// `main_at` is when `main` started.
    pub fn new(private: &Path, main_at: SystemTime) -> Self {
        Self {
            path: private.join("perf.jsonl"),
            main_at,
            last: None,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn append(&self, record: &PerfRecord) -> io::Result<()> {
        let mut line = serde_json::to_vec(record).expect("records serialize");
        line.push(b'\n');
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?
            .write_all(&line)
    }

    /// Records a launch. `frame_at` is the first frame with the page; `typeable` is when typing
    /// first worked and how that was established, if it was observed.
    pub fn launch(
        &mut self,
        version: &str,
        frame_at: SystemTime,
        typeable: Option<(SystemTime, &str)>,
    ) -> io::Result<PerfRecord> {
        let exec = process_start();
        let between = |from: SystemTime, to: SystemTime| to.duration_since(from).ok().map(ms);
        let record = PerfRecord::Launch {
            t: stamp(&now()),
            version: version.to_owned(),
            exec_at_ms: exec.and_then(|e| between(SystemTime::UNIX_EPOCH, e)),
            exec_to_main_ms: exec.and_then(|e| between(e, self.main_at)),
            main_to_frame_ms: between(self.main_at, frame_at).unwrap_or(0.0),
            exec_to_frame_ms: exec.and_then(|e| between(e, frame_at)),
            exec_to_typeable_ms: exec.zip(typeable).and_then(|(e, (at, _))| between(e, at)),
            typeable_by: typeable.map(|(_, by)| by.to_owned()),
            footprint_mb: usage().map(|u| mb(u.footprint)),
            marks: {
                let origin = exec.unwrap_or(self.main_at);
                take_marks()
                    .into_iter()
                    .map(|(label, at)| (label.to_owned(), between(origin, at).unwrap_or(0.0)))
                    .collect()
            },
        };
        self.last = usage().map(|u| (SystemTime::now(), u.cpu));
        self.append(&record)?;
        Ok(record)
    }

    /// Records footprint and the average CPU since the previous sample.
    pub fn sample(&mut self) -> io::Result<Option<PerfRecord>> {
        let Some(u) = usage() else { return Ok(None) };
        let at = SystemTime::now();
        let cpu_pct = match self.last {
            Some((then, cpu)) => {
                let wall = at.duration_since(then).unwrap_or_default().as_secs_f64();
                let used = u.cpu.saturating_sub(cpu).as_secs_f64();
                if wall > 0.0 {
                    (used / wall * 1000.0).round() / 10.0
                } else {
                    0.0
                }
            }
            None => 0.0,
        };
        self.last = Some((at, u.cpu));
        let record = PerfRecord::Sample {
            t: stamp(&now()),
            uptime_s: at
                .duration_since(self.main_at)
                .unwrap_or_default()
                .as_secs(),
            footprint_mb: mb(u.footprint),
            resident_mb: mb(u.resident),
            cpu_pct,
        };
        self.append(&record)?;
        Ok(Some(record))
    }
}

/// All records in a perf log, skipping lines that don't parse.
pub fn read(path: &Path) -> io::Result<Vec<PerfRecord>> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    Ok(io::BufReader::new(file)
        .lines()
        .map_while(Result::ok)
        .filter_map(|line| serde_json::from_str(&line).ok())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(target_os = "macos", target_os = "ios"))]
    #[test]
    fn this_process_reports_its_start_and_usage() {
        let start = process_start().expect("start time");
        assert!(start <= SystemTime::now());
        let u = usage().expect("usage");
        assert!(u.footprint > 0 && u.resident > 0);
    }

    #[test]
    fn launch_and_samples_round_trip_through_the_log() {
        let dir = tempfile::tempdir().unwrap();
        let mut log = PerfLog::new(dir.path(), SystemTime::now());
        log.launch(
            "test",
            SystemTime::now(),
            Some((SystemTime::now(), "focus")),
        )
        .unwrap();
        log.sample().unwrap();
        let records = read(log.path()).unwrap();
        assert!(matches!(records.first(), Some(PerfRecord::Launch { .. })));
        if usage().is_some() {
            assert!(matches!(records.get(1), Some(PerfRecord::Sample { .. })));
        }
    }
}
