//! Throwaway micro-benchmark for /tmp/editor-plan/infra.md.
//! Same text and same edit sequence for every rope; positions are UTF-8 byte
//! offsets (pile-markdown's native unit), so ropey 1.x pays byte_to_char.
use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, Instant};

struct Counting;
static LIVE: AtomicIsize = AtomicIsize::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        LIVE.fetch_add(l.size() as isize, Ordering::Relaxed);
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size() as isize, Ordering::Relaxed);
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        LIVE.fetch_add(n as isize - l.size() as isize, Ordering::Relaxed);
        System.realloc(p, l, n)
    }
}
#[global_allocator]
static A: Counting = Counting;
fn live() -> isize {
    LIVE.load(Ordering::Relaxed)
}

const TARGET: usize = 1 << 20;
const INSERTS: usize = 10_000;
const QUERIES: usize = 100_000;
const CLONES: usize = 1_000_000;

fn make_text(rng: &mut fastrand::Rng) -> String {
    let words = ["the", "quick", "brown", "fox", "jumps", "over", "lazy", "dog", "**bold**", "`code`"];
    let exotic = ["café", "中文字", "😀", "naïve", "שלום"];
    let mut s = String::with_capacity(TARGET + 256);
    while s.len() < TARGET {
        let n = rng.usize(3..20);
        for i in 0..n {
            if i > 0 {
                s.push(' ');
            }
            if rng.u8(..) < 13 {
                s.push_str(exotic[rng.usize(..exotic.len())]);
            } else {
                s.push_str(words[rng.usize(..words.len())]);
            }
        }
        s.push('\n');
    }
    s
}

fn floor(s: &str, mut b: usize) -> usize {
    while !s.is_char_boundary(b) {
        b -= 1;
    }
    b
}

struct Plan {
    text: String,
    inserts: Vec<usize>,
    final_text: String,
    queries: Vec<usize>,
    lines: Vec<usize>,
    snap_edits: Vec<usize>,
}

fn plan() -> Plan {
    let mut rng = fastrand::Rng::with_seed(0x5eed);
    let text = make_text(&mut rng);
    let mut mirror = text.clone();
    let mut inserts = Vec::with_capacity(INSERTS);
    for _ in 0..INSERTS {
        let b = floor(&mirror, rng.usize(..=mirror.len()));
        mirror.insert(b, 'x');
        inserts.push(b);
    }
    let queries = (0..QUERIES).map(|_| floor(&mirror, rng.usize(..=mirror.len()))).collect();
    let nlines = mirror.matches('\n').count();
    let lines = (0..QUERIES).map(|_| rng.usize(..nlines)).collect();
    let mut mirror2 = mirror.clone();
    let snap_edits = (0..INSERTS)
        .map(|_| {
            let b = floor(&mirror2, rng.usize(..=mirror2.len()));
            mirror2.insert(b, 'y');
            b
        })
        .collect();
    Plan { text, inserts, final_text: mirror, queries, lines, snap_edits }
}

struct Row {
    name: &'static str,
    build: Duration,
    insert: Duration,
    clone_ns: f64,
    snap_insert: Duration,
    snap_bytes: isize,
    to_utf16: Duration,
    from_utf16: Duration,
    byte_to_line: Duration,
    line_to_byte: Duration,
}

trait Bench: Clone {
    const NAME: &'static str;
    fn build(s: &str) -> Self;
    fn insert(&mut self, byte: usize, s: &str);
    fn to_utf16(&self, byte: usize) -> usize;
    fn from_utf16(&self, u: usize) -> usize;
    fn byte_to_line(&self, byte: usize) -> usize;
    fn line_to_byte(&self, line: usize) -> usize;
    fn string(&self) -> String;
}

impl Bench for ropey1::Rope {
    const NAME: &'static str = "ropey 1.6.1 (char-indexed; +byte_to_char)";
    fn build(s: &str) -> Self {
        ropey1::Rope::from_str(s)
    }
    fn insert(&mut self, byte: usize, s: &str) {
        let c = self.byte_to_char(byte);
        ropey1::Rope::insert(self, c, s)
    }
    fn to_utf16(&self, byte: usize) -> usize {
        self.char_to_utf16_cu(self.byte_to_char(byte))
    }
    fn from_utf16(&self, u: usize) -> usize {
        self.char_to_byte(self.utf16_cu_to_char(u))
    }
    fn byte_to_line(&self, byte: usize) -> usize {
        ropey1::Rope::byte_to_line(self, byte)
    }
    fn line_to_byte(&self, line: usize) -> usize {
        ropey1::Rope::line_to_byte(self, line)
    }
    fn string(&self) -> String {
        self.to_string()
    }
}

impl Bench for ropey2::Rope {
    const NAME: &'static str = "ropey 2.0.0-beta.1 (byte-indexed)";
    fn build(s: &str) -> Self {
        ropey2::Rope::from_str(s)
    }
    fn insert(&mut self, byte: usize, s: &str) {
        ropey2::Rope::insert(self, byte, s)
    }
    fn to_utf16(&self, byte: usize) -> usize {
        self.byte_to_utf16_idx(byte)
    }
    fn from_utf16(&self, u: usize) -> usize {
        self.utf16_to_byte_idx(u)
    }
    fn byte_to_line(&self, byte: usize) -> usize {
        self.byte_to_line_idx(byte, ropey2::LineType::LF_CR)
    }
    fn line_to_byte(&self, line: usize) -> usize {
        self.line_to_byte_idx(line, ropey2::LineType::LF_CR)
    }
    fn string(&self) -> String {
        self.to_string()
    }
}

impl Bench for crop::Rope {
    const NAME: &'static str = "crop 0.4.3 (byte-indexed)";
    fn build(s: &str) -> Self {
        crop::Rope::from(s)
    }
    fn insert(&mut self, byte: usize, s: &str) {
        crop::Rope::insert(self, byte, s)
    }
    fn to_utf16(&self, byte: usize) -> usize {
        self.utf16_code_unit_of_byte(byte)
    }
    fn from_utf16(&self, u: usize) -> usize {
        self.byte_of_utf16_code_unit(u)
    }
    fn byte_to_line(&self, byte: usize) -> usize {
        self.line_of_byte(byte)
    }
    fn line_to_byte(&self, line: usize) -> usize {
        self.byte_of_line(line)
    }
    fn string(&self) -> String {
        self.to_string()
    }
}

impl Bench for xi_rope::Rope {
    const NAME: &'static str = "lapce-xi-rope 0.4.0 (byte-indexed)";
    fn build(s: &str) -> Self {
        xi_rope::Rope::from(s)
    }
    fn insert(&mut self, byte: usize, s: &str) {
        self.edit(byte..byte, s)
    }
    fn to_utf16(&self, byte: usize) -> usize {
        self.count::<xi_rope::rope::Utf16CodeUnitsMetric>(byte)
    }
    fn from_utf16(&self, u: usize) -> usize {
        self.count_base_units::<xi_rope::rope::Utf16CodeUnitsMetric>(u)
    }
    fn byte_to_line(&self, byte: usize) -> usize {
        self.line_of_offset(byte)
    }
    fn line_to_byte(&self, line: usize) -> usize {
        self.offset_of_line(line)
    }
    fn string(&self) -> String {
        String::from(self)
    }
}

fn time<T>(f: impl FnOnce() -> T) -> (T, Duration) {
    let t = Instant::now();
    let r = f();
    (r, t.elapsed())
}

fn run<R: Bench>(p: &Plan, utf16_queries: &[usize]) -> Row {
    let mut build = Duration::MAX;
    for _ in 0..5 {
        let (r, d) = time(|| R::build(&p.text));
        black_box(r);
        build = build.min(d);
    }
    let mut rope = R::build(&p.text);
    let ((), insert) = time(|| {
        for &b in &p.inserts {
            rope.insert(b, "x");
        }
    });
    assert_eq!(rope.string(), p.final_text, "{} diverged", R::NAME);

    let (_, d) = time(|| {
        for _ in 0..CLONES {
            black_box(black_box(&rope).clone());
        }
    });
    let clone_ns = d.as_nanos() as f64 / CLONES as f64;

    // Undo-by-snapshot: keep every pre-edit state alive.
    let before = live();
    let mut work = rope.clone();
    let mut snaps = Vec::with_capacity(INSERTS);
    let ((), snap_insert) = time(|| {
        for &b in &p.snap_edits {
            snaps.push(work.clone());
            work.insert(b, "y");
        }
    });
    let snap_bytes = live() - before;
    drop(snaps);
    drop(work);

    let (s, to_utf16) = time(|| p.queries.iter().map(|&b| rope.to_utf16(b)).sum::<usize>());
    black_box(s);
    let (s, from_utf16) = time(|| utf16_queries.iter().map(|&u| rope.from_utf16(u)).sum::<usize>());
    black_box(s);
    let (s, byte_to_line) = time(|| p.queries.iter().map(|&b| rope.byte_to_line(b)).sum::<usize>());
    black_box(s);
    let (s, line_to_byte) = time(|| p.lines.iter().map(|&l| rope.line_to_byte(l)).sum::<usize>());
    black_box(s);
    Row { name: R::NAME, build, insert, clone_ns, snap_insert, snap_bytes, to_utf16, from_utf16, byte_to_line, line_to_byte }
}

fn per(d: Duration, n: usize) -> String {
    format!("{:.0} ns", d.as_nanos() as f64 / n as f64)
}

fn main() {
    let p = plan();
    let total_u16: usize = p.final_text.encode_utf16().count();
    let mut rng = fastrand::Rng::with_seed(7);
    let utf16_queries: Vec<usize> = (0..QUERIES).map(|_| rng.usize(..=total_u16)).collect();
    println!(
        "text: {} bytes, {} chars, {} utf16 units, {} lines; {} inserts; {} queries; {} clones",
        p.text.len(),
        p.text.chars().count(),
        p.text.encode_utf16().count(),
        p.text.matches('\n').count(),
        INSERTS,
        QUERIES,
        CLONES
    );
    let rows = [
        run::<ropey1::Rope>(&p, &utf16_queries),
        run::<ropey2::Rope>(&p, &utf16_queries),
        run::<crop::Rope>(&p, &utf16_queries),
        run::<xi_rope::Rope>(&p, &utf16_queries),
    ];
    println!("| rope | build 1 MB | insert (per op) | clone | clone+insert, 10k snapshots kept (per op / retained) | byte→utf16 | utf16→byte | byte→line | line→byte |");
    println!("|---|---|---|---|---|---|---|---|---|");
    for r in &rows {
        println!(
            "| {} | {:.2} ms | {} | {:.1} ns | {} / {:.1} MB ({:.0} B/snapshot) | {} | {} | {} | {} |",
            r.name,
            r.build.as_secs_f64() * 1e3,
            per(r.insert, INSERTS),
            r.clone_ns,
            per(r.snap_insert, INSERTS),
            r.snap_bytes as f64 / 1e6,
            r.snap_bytes as f64 / INSERTS as f64,
            per(r.to_utf16, QUERIES),
            per(r.from_utf16, QUERIES),
            per(r.byte_to_line, QUERIES),
            per(r.line_to_byte, QUERIES),
        );
    }
}
