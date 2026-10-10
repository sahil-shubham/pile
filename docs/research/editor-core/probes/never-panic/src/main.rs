//! Can pulldown-cmark be made to crash or blow up? Each case runs in a child process so stack
//! overflows and aborts are observed, not fatal to the driver.
//!
//!   neverpanic                 run every case against both versions, report
//!   neverpanic one VER CASE N  run one case (child mode)

use std::process::Command;
use std::time::{Duration, Instant};

fn input(case: &str, n: usize) -> String {
    match case {
        "issue1129" => "+\t[\u{0}]:d\n\u{b}".to_string(),
        "issue1129_typable" => "- [o]:u\n    \t".to_string(),
        "issue1129_quote" => "> - [o]:u\n>     \t".to_string(),
        "issue1084" => "* [ ] ~![=?\\*\x0c\x00\x00  \x0d* [  1=1\x00\x0d<!]:[=?\\\x0d\x0c\n* [ ] \x0d\x0c%    ".to_string(),
        "quote" => format!("{} a\n", ">".repeat(n)),
        "list" => (0..n).map(|i| format!("{}- a\n", "  ".repeat(i))).collect(),
        "ordered" => (0..n).map(|i| format!("{}1. a\n", "   ".repeat(i))).collect(),
        "brackets_open" => "[".repeat(n),
        "brackets_balanced" => format!("{}a{}", "[".repeat(n), "]".repeat(n)),
        "links_open" => "[a](".repeat(n),
        "images_open" => "![".repeat(n),
        "emph_balanced" => format!("{}a{}", "*".repeat(n), "*".repeat(n)),
        "emph_mixed" => "*a _b ".repeat(n),
        "underscore_run" => format!("a{}b", "_".repeat(n)),
        "backticks" => "`".repeat(n),
        "backtick_runs" => (1..=n.min(3000)).map(|i| format!("{} ", "`".repeat(i))).collect(),
        "table_wide" => format!("{}|\n{}|\n", "|a".repeat(n), "|-".repeat(n)),
        "table_cells_many_rows" => {
            let mut s = String::from("|a|b|\n|-|-|\n");
            for _ in 0..n {
                s.push_str("|x|y|\n");
            }
            s
        }
        "html_open" => "<a ".repeat(n),
        "refdefs" => (0..n).map(|i| format!("[r{i}]: /u{i}\n")).collect::<String>() + "[r0] [r1]\n",
        "footnote_defs" => (0..n).map(|i| format!("[^f{i}]: x [^f{}]\n", i + 1)).collect(),
        "strike" => "~~a ".repeat(n),
        "tasks" => (0..n).map(|_| "- [ ] a\n").collect(),
        "math" => "$a ".repeat(n),
        "entity" => "&#".repeat(n),
        "autolink" => "<http://".repeat(n),
        "setext_storm" => "a\n=\n".repeat(n),
        "lazy_quote" => (0..n).map(|_| "> a\nb\n").collect(),
        "control" => "\u{0}\u{b}\t\r".repeat(n),
        _ => panic!("unknown case {case}"),
    }
}

fn run<'a, I: Iterator<Item = (E, std::ops::Range<usize>)>, E>(iter: I) -> usize {
    iter.map(|(_, r)| r.end - r.start).fold(0, usize::wrapping_add)
}

fn child(ver: &str, case: &str, n: usize, all: bool) {
    let text = input(case, n);
    let start = Instant::now();
    let sum = match ver {
        "rel" => {
            use pd_rel::{Options, Parser};
            let o = if all {
                Options::all() - Options::ENABLE_YAML_STYLE_METADATA_BLOCKS - Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS
            } else {
                Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH
            };
            run(Parser::new_ext(&text, o).into_offset_iter())
        }
        _ => {
            use pd_main::{Options, Parser};
            let o = if all {
                Options::all() - Options::ENABLE_YAML_STYLE_METADATA_BLOCKS - Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS
            } else {
                Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH
            };
            run(Parser::new_ext(&text, o).into_offset_iter())
        }
    };
    println!("{} {}", start.elapsed().as_micros(), sum);
}

const CASES: &[(&str, &[usize])] = &[
    ("issue1129", &[1]),
    ("issue1129_typable", &[1]),
    ("issue1129_quote", &[1]),
    ("issue1084", &[1]),
    ("quote", &[1_000, 10_000, 100_000, 1_000_000]),
    ("list", &[100, 1_000, 3_000]),
    ("ordered", &[100, 1_000, 3_000]),
    ("brackets_open", &[10_000, 100_000, 1_000_000]),
    ("brackets_balanced", &[10_000, 100_000, 1_000_000]),
    ("links_open", &[10_000, 100_000]),
    ("images_open", &[10_000, 100_000]),
    ("emph_balanced", &[10_000, 100_000, 1_000_000]),
    ("emph_mixed", &[10_000, 100_000]),
    ("underscore_run", &[100_000, 1_000_000]),
    ("backticks", &[100_000, 1_000_000]),
    ("backtick_runs", &[1_000, 3_000]),
    ("table_wide", &[1_000, 10_000, 50_000]),
    ("table_cells_many_rows", &[10_000, 100_000]),
    ("html_open", &[10_000, 100_000]),
    ("refdefs", &[10_000, 100_000]),
    ("footnote_defs", &[10_000, 100_000]),
    ("strike", &[10_000, 100_000]),
    ("tasks", &[10_000, 100_000]),
    ("math", &[10_000, 100_000]),
    ("entity", &[100_000, 1_000_000]),
    ("autolink", &[10_000, 100_000]),
    ("setext_storm", &[10_000, 100_000]),
    ("lazy_quote", &[10_000, 100_000]),
    ("control", &[10_000, 100_000]),
];

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("one") {
        let n = args[4].parse().unwrap();
        child(&args[2], &args[3], n, args.get(5).map(String::as_str) == Some("all"));
        return;
    }
    let exe = std::env::current_exe().unwrap();
    for all in [false, true] {
        println!("== options: {}", if all { "all (no metadata)" } else { "tables+tasks+strike" });
        for (case, sizes) in CASES {
            for &n in *sizes {
                let bytes = input(case, n).len();
                let mut line = format!("{case:<22} n={n:<8} {:>9}B", bytes);
                for ver in ["rel", "main"] {
                    let mut cmd = Command::new(&exe);
                    cmd.args(["one", ver, case, &n.to_string()]);
                    if all {
                        cmd.arg("all");
                    }
                    let t = Instant::now();
                    let mut child = cmd.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap();
                    let deadline = Duration::from_secs(20);
                    let status = loop {
                        if let Some(s) = child.try_wait().unwrap() {
                            break Some(s);
                        }
                        if t.elapsed() > deadline {
                            let _ = child.kill();
                            break None;
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    };
                    let out = child.wait_with_output().unwrap();
                    let result = match status {
                        None => "TIMEOUT>20s".to_string(),
                        Some(s) if s.success() => {
                            let us: u64 = String::from_utf8_lossy(&out.stdout).split_whitespace().next().unwrap_or("0").parse().unwrap_or(0);
                            format!("{:.2}ms", us as f64 / 1000.0)
                        }
                        Some(s) => {
                            let err = String::from_utf8_lossy(&out.stderr);
                            let kind = if err.contains("overflow") || err.contains("stack") {
                                "STACK OVERFLOW"
                            } else if err.contains("panicked") {
                                "PANIC"
                            } else {
                                "CRASH"
                            };
                            use std::os::unix::process::ExitStatusExt;
                            format!("{kind}({:?}/{:?})", s.code(), s.signal())
                        }
                    };
                    line.push_str(&format!("  {ver}: {result:<24}"));
                }
                println!("{line}");
            }
        }
    }
}
