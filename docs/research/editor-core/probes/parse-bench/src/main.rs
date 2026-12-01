use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use pulldown_cmark::{Event, Options, Parser, Tag};

// Folders of `.md` files to concatenate, relative to this crate (run it from here). The measurements in
// `parsing.md` §4 also included a private repo of agent skills, which isn't public; add any folder of notes.
const ROOTS: &[&str] = &["../../../.."];
const SIZES: &[(usize, &str)] = &[
    (10 * 1024, "10 KB"),
    (100 * 1024, "100 KB"),
    (1024 * 1024, "1 MB"),
    (5 * 1024 * 1024, "5 MB"),
];
const RUNS: usize = 20;
const WARMUP: usize = 2;

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name();
        if name.to_string_lossy().starts_with('.') || name == "node_modules" || name == "target" {
            continue;
        }
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "md") {
            out.push(p);
        }
    }
}

fn corpus() -> (String, usize) {
    let mut files = Vec::new();
    for r in ROOTS {
        walk(Path::new(r), &mut files);
    }
    files.sort();
    let mut s = String::new();
    let n = files.len();
    for f in files {
        if let Ok(t) = std::fs::read_to_string(&f) {
            s.push_str(&t);
            if !s.ends_with('\n') {
                s.push('\n');
            }
            s.push('\n');
        }
    }
    (s, n)
}

fn cut(s: &str, n: usize) -> &str {
    if s.len() <= n {
        return s;
    }
    let mut end = n;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    match s[..end].rfind('\n') {
        Some(i) => &s[..=i],
        None => &s[..end],
    }
}

fn pd_opts() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
}

fn pd_pile_opts() -> Options {
    pd_opts() | Options::ENABLE_MATH | Options::ENABLE_FOOTNOTES | Options::ENABLE_GFM
}

fn pd_offset(doc: &str, opts: Options) -> usize {
    let mut n = 0usize;
    for (ev, r) in Parser::new_ext(doc, opts).into_offset_iter() {
        black_box(&ev);
        n = n.wrapping_add(r.end);
    }
    n
}

fn pd_firstpass(doc: &str) -> usize {
    let p = Parser::new_ext(doc, pd_opts());
    black_box(&p);
    p.reference_definitions().iter().count()
}

fn comrak_opts() -> comrak::Options<'static> {
    let mut o = comrak::Options::default();
    o.extension.table = true;
    o.extension.tasklist = true;
    o.extension.strikethrough = true;
    o.extension.front_matter_delimiter = Some("---".to_string());
    o
}

fn comrak_parse(doc: &str, o: &comrak::Options) -> usize {
    let arena = comrak::Arena::new();
    let root = comrak::parse_document(&arena, doc, o);
    root.descendants().count()
}

fn mdrs_opts() -> markdown::ParseOptions {
    let mut o = markdown::ParseOptions::gfm();
    o.constructs.frontmatter = true;
    o
}

fn mdrs_parse(doc: &str, o: &markdown::ParseOptions) -> usize {
    let tree = markdown::to_mdast(doc, o).unwrap();
    black_box(&tree);
    tree.children().map_or(0, |c| c.len())
}

struct Stats {
    p50: Duration,
    p99: Duration,
    min: Duration,
}

fn time(mut f: impl FnMut() -> usize) -> Stats {
    for _ in 0..WARMUP {
        black_box(f());
    }
    let mut v: Vec<Duration> = (0..RUNS)
        .map(|_| {
            let t = Instant::now();
            black_box(f());
            t.elapsed()
        })
        .collect();
    v.sort();
    // nearest-rank percentiles; with 20 samples p99 is the max sample
    let rank = |p: f64| v[((p * RUNS as f64).ceil() as usize).clamp(1, RUNS) - 1];
    Stats { p50: rank(0.50), p99: rank(0.99), min: v[0] }
}

fn fmt(d: Duration) -> String {
    let us = d.as_secs_f64() * 1e6;
    if us < 1000.0 {
        format!("{us:.1} µs")
    } else {
        format!("{:.2} ms", us / 1000.0)
    }
}

fn row(parser: &str, size: &str, bytes: usize, s: Stats) {
    let mbps = bytes as f64 / s.p50.as_secs_f64() / 1e6;
    println!(
        "| {parser} | {size} | {} | {} | {} | {mbps:.0} MB/s |",
        fmt(s.p50),
        fmt(s.p99),
        fmt(s.min)
    );
}

fn bench(which: &str) {
    let (all, nfiles) = corpus();
    let tables = all.lines().filter(|l| l.trim_start().starts_with('|')).count();
    let fences = all.lines().filter(|l| l.trim_start().starts_with("```")).count();
    eprintln!(
        "corpus: {nfiles} files, {} bytes, {} lines, {tables} table-ish lines, {fences} fence lines",
        all.len(),
        all.lines().count()
    );
    println!("| parser | size | p50 | p99 | min | throughput@p50 |");
    println!("|---|---|---|---|---|---|");
    let co = comrak_opts();
    let mo = mdrs_opts();
    for &(n, label) in SIZES {
        let doc = cut(&all, n);
        let b = doc.len();
        if which == "all" || which == "pd" {
            row("pulldown offset_iter (GFM4)", label, b, time(|| pd_offset(doc, pd_opts())));
            row("pulldown offset_iter (+math,footnotes,gfm)", label, b, time(|| pd_offset(doc, pd_pile_opts())));
            row("pulldown first pass only", label, b, time(|| pd_firstpass(doc)));
        }
        if which == "all" || which == "comrak" {
            row("comrak parse_document", label, b, time(|| comrak_parse(doc, &co)));
        }
        if (which == "all" || which == "mdrs") && n <= 1024 * 1024 {
            row("markdown-rs to_mdast", label, b, time(|| mdrs_parse(doc, &mo)));
        }
        if which == "mdrs5" && n > 1024 * 1024 {
            row("markdown-rs to_mdast", label, b, time(|| mdrs_parse(doc, &mo)));
        }
    }
}

/// Region-parse cost: parse `doc[a..b]` for windows of a few block sizes,
/// starting/ending at blank lines, with a broken-link callback (the way a
/// region reparse would inject document-level refdefs).
fn slice_bench() {
    let (all, _) = corpus();
    let doc = cut(&all, 1024 * 1024);
    println!("| window | p50 | p99 |");
    println!("|---|---|---|");
    for want in [256usize, 1024, 4096, 16384] {
        // window starting after the first blank line past the midpoint
        let mid = doc.len() / 2;
        let a = doc[mid..].find("\n\n").map(|i| mid + i + 2).unwrap();
        let b = doc[a + want..].find("\n\n").map(|i| a + want + i + 2).unwrap();
        let s = &doc[a..b];
        let st = time(|| {
            let mut n = 0;
            let cb = |_l: pulldown_cmark::BrokenLink<'_>| None;
            for (ev, r) in
                Parser::new_with_broken_link_callback(s, pd_opts(), Some(cb)).into_offset_iter()
            {
                black_box(&ev);
                n += r.start + a;
            }
            n
        });
        println!("| {} B | {} | {} |", s.len(), fmt(st.p50), fmt(st.p99));
    }
}

fn probe() {
    let doc = "---\ntitle: x\n---\n# Head *em*\n\n- [ ] task ~~gone~~\n- [x] done\n\n| a | b |\n|---|:-:|\n| 1 | `c` |\n|x|\n\n    indented\n\n[r]\n\n[r]: /u \"t\"\n[r]: /second\n\nSetext\n---\n";
    println!("INPUT {doc:?}");
    for (ev, r) in Parser::new_ext(doc, pd_opts()).into_offset_iter() {
        let txt = &doc[r.clone()];

        let tag = match &ev {
            Event::Start(Tag::Link { dest_url, .. }) => format!("Start(Link {dest_url})"),
            e => format!("{e:?}"),
        };
        println!("{:>3}..{:<3} {tag:<55} {txt:?}", r.start, r.end);
    }
    // markdown-rs: are offsets bytes or chars?
    let t = "é *x*";
    let tree = markdown::to_mdast(t, &markdown::ParseOptions::default()).unwrap();
    let para = &tree.children().unwrap()[0];
    for c in para.children().unwrap() {
        println!("markdown-rs {:?} pos {:?}", c.to_string(), c.position());
    }
    // comrak sourcepos for the same
    let arena = comrak::Arena::new();
    let root = comrak::parse_document(&arena, t, &comrak::Options::default());
    for n in root.descendants() {
        println!("comrak {:?} {}", std::mem::discriminant(&n.data().value), n.data().sourcepos);
    }
}
fn dump(label: &str, doc: &str, opts: Options) {
    println!("== {label}: {doc:?}");
    let cb = |l: pulldown_cmark::BrokenLink<'_>| {
        (l.reference.as_ref() == "ext").then(|| ("/from-callback".into(), "".into()))
    };
    for (ev, r) in Parser::new_with_broken_link_callback(doc, opts, Some(cb)).into_offset_iter() {
        let shown = match &ev {
            Event::Start(Tag::Link { link_type, dest_url, .. }) => format!("Start(Link {link_type:?} {dest_url})"),
            e => format!("{e:?}"),
        };
        println!("  {:>3}..{:<3} {shown:<50} {:?}", r.start, r.end, &doc[r.clone()]);
    }
}

fn probe2() {
    let o = pd_opts();
    dump("mid-doc yaml", "a\n\n---\ntext\n\nmore\n---\n", o);
    dump("mid-doc --- no close", "a\n\n---\ntext\n\nmore\n", o);
    dump("unclosed fence", "a\n\n```\ncode\n\nb\n", o);
    dump("closed fence then blank", "```\ncode\n```\n\nb\n", o);
    dump("html type 2 unclosed", "<!--\nx\n\ny\n", o);
    dump("html type 6 blank", "<div>\nx\n\ny\n", o);
    dump("table after para", "foo\n| a | b |\n|---|---|\n| 1 | 2 |\n", o);
    dump("loose by later item", "- a\n- b\n\n- c\n", o);
    dump("setext", "para\n===\n", o);
    dump("refdef via callback", "[ext] and [ext][] and [x][ext]\n", o);
    dump("indented code across blank", "    a\n\n    b\n", o);
    dump("gfm footnote undefined", "x[^n]\n", o | Options::ENABLE_FOOTNOTES);
    dump("old footnote undefined", "x[^n]\n", o | Options::ENABLE_OLD_FOOTNOTES);
    dump("display math blank", "$$\na\n\nb\n$$\n", o | Options::ENABLE_MATH);
    let r = std::panic::catch_unwind(|| {
        Parser::new_ext("+\t[\u{0}]:d\n\u{b}", Options::empty()).into_offset_iter().count()
    });
    println!("issue 1129 repro: {}", if r.is_err() { "PANICS" } else { "ok" });
}

fn main() {
    let arg = std::env::args().nth(1).unwrap_or_else(|| "all".into());
    match arg.as_str() {
        "probe" => probe(),
        "probe2" => probe2(),
        "dump" => {
            let (all, _) = corpus();
            for &(n, _) in SIZES {
                std::fs::write(format!("/tmp/editor-plan/bench/corpus-{n}.md"), cut(&all, n)).unwrap();
            }
        }
        "slice" => slice_bench(),
        other => bench(other),
    }
}
