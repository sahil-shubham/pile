// Benchmark 2: saving under power loss, as verified Rust over a trusted crash model of the
// filesystem (the PoWER / verified-storage pattern, on files instead of persistent memory).
//
// The executable `save` below is real Rust: with `verus --compile` its file operations run
// against std::fs (the bodies marked external_body are trusted, not verified). What is verified:
// after EVERY file operation the state is crash-safe, i.e. every state a power loss at that
// point can leave satisfies the property. Mirrors crates/pile-core/src/save.rs:120 (`replace`),
// crates/pile-core/src/doc.rs:602 (`save_unless_changed`), log.rs:1271 (`DocLog::sync`).
//
// Crash model (trusted, `outcome`):
//  * the log: whole records, any prefix between what was flushed and what was written (a torn
//    last record is cut by its checksum, log.rs:905);
//  * an unflushed file keeps any prefix of what was written to it ("lost or partly kept");
//  * a rename is atomic but not durable: until the folder is flushed, the name can point at
//    either file.
// Not modelled here: another app writing between steps (G7), several pages, segment rolls.
//
// Run: verus bench2_save.rs                         (correct order verifies)
//      verus bench2_save.rs --cfg bug_ack_early      (acknowledge before the folder flush)
//      verus bench2_save.rs --cfg bug_rename_first   (rename before the log flush; the order
//                                                     doc.rs:604..628 has today, see report)
use vstd::prelude::*;

verus! {

pub enum Ptr { Old, New }

pub struct Fs {
    pub log_d: Seq<Seq<u8>>,      // log records flushed
    pub log_v: Seq<Seq<u8>>,      // log records written (flushed ones first)
    pub tmp: Option<Seq<u8>>,     // the temp file's written content
    pub tmp_flushed: bool,
    pub dir_v: Ptr,               // what the page name points at now
    pub dir_d: Ptr,               // what it points at after a power loss, once the folder is flushed
}

// The page's text if the power fails and the name points at `p`.
pub open spec fn page_is(fs: Fs, old_text: Seq<u8>, p: Ptr, page: Seq<u8>) -> bool {
    match p {
        Ptr::Old => page == old_text,
        Ptr::New => match fs.tmp {
            Some(c) => if fs.tmp_flushed { page == c } else { page.is_prefix_of(c) },
            None => false,
        },
    }
}

// Every (log, page) a power loss in state `fs` can leave.
pub open spec fn outcome(fs: Fs, old_text: Seq<u8>, log: Seq<Seq<u8>>, page: Seq<u8>) -> bool {
    fs.log_d.is_prefix_of(log) && log.is_prefix_of(fs.log_v)
    && (page_is(fs, old_text, fs.dir_d, page) || page_is(fs, old_text, fs.dir_v, page))
}

// After recovery: the page is the old or the new text, never a mix (G3-ish); if it's the new
// text the log has it (G2, write-ahead); once acknowledged it is the new text (G1).
pub open spec fn good(old_text: Seq<u8>, new_text: Seq<u8>, acked: bool, log: Seq<Seq<u8>>, page: Seq<u8>) -> bool {
    (page == old_text || page == new_text)
    && (page == new_text ==> log.contains(new_text))
    && (acked ==> page == new_text)
}

pub open spec fn crash_safe(fs: Fs, old_text: Seq<u8>, new_text: Seq<u8>, acked: bool) -> bool {
    forall|log: Seq<Seq<u8>>, page: Seq<u8>| #[trigger] outcome(fs, old_text, log, page)
        ==> good(old_text, new_text, acked, log, page)
}

// The one lemma the SMT solver needed spelled out: a prefix keeps what it contains.
proof fn prefix_keeps(a: Seq<Seq<u8>>, b: Seq<Seq<u8>>, x: Seq<u8>)
    requires a.is_prefix_of(b), a.contains(x)
    ensures b.contains(x)
{
    let i = choose|i: int| 0 <= i < a.len() && a[i] == x;
    assert(b[i] == x);
}

// ---- The real filesystem, behind a trusted specification ----

#[verifier::external_body]
pub struct Real {
    log: std::fs::File,
    dir: std::path::PathBuf,
    page: std::path::PathBuf,
    tmp: std::path::PathBuf,
}

impl Real {
    pub uninterp spec fn view(&self) -> Fs;

    #[verifier::external_body]
    pub fn log_append(&mut self, rec: &[u8])
        ensures final(self).view() == (Fs { log_v: old(self).view().log_v.push(rec@), ..old(self).view() })
    {
        use std::io::Write;
        self.log.write_all(rec).unwrap();
    }

    #[verifier::external_body]
    pub fn log_flush(&mut self)
        ensures final(self).view() == (Fs { log_d: old(self).view().log_v, ..old(self).view() })
    {
        self.log.sync_all().unwrap(); // pile: F_FULLFSYNC, save.rs:31
    }

    #[verifier::external_body]
    pub fn tmp_write(&mut self, text: &[u8])
        requires old(self).view().tmp is None
        ensures final(self).view() == (Fs { tmp: Some(text@), tmp_flushed: false, ..old(self).view() })
    {
        std::fs::write(&self.tmp, text).unwrap();
    }

    #[verifier::external_body]
    pub fn tmp_flush(&mut self)
        ensures final(self).view() == (Fs { tmp_flushed: true, ..old(self).view() })
    {
        std::fs::File::open(&self.tmp).unwrap().sync_all().unwrap();
    }

    #[verifier::external_body]
    pub fn rename_over(&mut self)
        ensures final(self).view() == (Fs { dir_v: Ptr::New, ..old(self).view() })
    {
        std::fs::rename(&self.tmp, &self.page).unwrap(); // pile: renamex_np RENAME_SWAP, save.rs:238
    }

    #[verifier::external_body]
    pub fn dir_flush(&mut self)
        ensures final(self).view() == (Fs { dir_d: old(self).view().dir_v, ..old(self).view() })
    {
        std::fs::File::open(&self.dir).unwrap().sync_all().unwrap();
    }
}

// ---- The verified save ----

pub open spec fn clean(fs: Fs) -> bool {
    fs.log_d == fs.log_v && fs.tmp is None && !fs.tmp_flushed
    && fs.dir_v == Ptr::Old && fs.dir_d == Ptr::Old
}

// Returns once the save is acknowledged (pile: `Event::Saved`, writer.rs:261).
pub fn save(disk: &mut Real, text: &[u8], Ghost(old_text): Ghost<Seq<u8>>) -> (acked: bool)
    requires clean(old(disk).view()), text@ != old_text
    ensures acked, crash_safe(final(disk).view(), old_text, text@, true)
{
    let ghost new_text = text@;
    assert(crash_safe(disk.view(), old_text, new_text, false));

    disk.log_append(text);
    assert(crash_safe(disk.view(), old_text, new_text, false));

    #[cfg(not(bug_rename_first))]
    {
        disk.log_flush();
        assert(disk.view().log_d.contains(new_text)) by {
            assert(disk.view().log_d[disk.view().log_d.len() - 1] == new_text);
        }
        assert(crash_safe(disk.view(), old_text, new_text, false)) by {
            assert forall|log: Seq<Seq<u8>>, page: Seq<u8>| #[trigger] outcome(disk.view(), old_text, log, page)
                implies good(old_text, new_text, false, log, page) by {
                prefix_keeps(disk.view().log_d, log, new_text);
            }
        }
    }

    disk.tmp_write(text);
    assert(crash_safe(disk.view(), old_text, new_text, false));
    disk.tmp_flush();
    assert(crash_safe(disk.view(), old_text, new_text, false));

    disk.rename_over();
    assert(crash_safe(disk.view(), old_text, new_text, false)) by {
        assert forall|log: Seq<Seq<u8>>, page: Seq<u8>| #[trigger] outcome(disk.view(), old_text, log, page)
            implies good(old_text, new_text, false, log, page) by {
            if disk.view().log_d.contains(new_text) {
                prefix_keeps(disk.view().log_d, log, new_text);
            }
        }
    }

    #[cfg(bug_rename_first)]
    {
        disk.log_flush();
    }

    #[cfg(bug_ack_early)]
    {
        assert(crash_safe(disk.view(), old_text, new_text, true)); // fails: dir_d is still Old
    }

    disk.dir_flush();
    assert(crash_safe(disk.view(), old_text, new_text, true)) by {
        assert forall|log: Seq<Seq<u8>>, page: Seq<u8>| #[trigger] outcome(disk.view(), old_text, log, page)
            implies good(old_text, new_text, true, log, page) by {
            prefix_keeps(disk.view().log_d, log, new_text);
        }
    }
    true
}

// Counterexample for bug_rename_first, by hand: after log_append, tmp_write, tmp_flush,
// rename_over, the power fails; the log keeps the flushed prefix (without the record) and the
// name points at the new file. The page holds text the log doesn't: G2 broken.
proof fn rename_first_witness(old_text: Seq<u8>, new_text: Seq<u8>, base: Seq<Seq<u8>>)
    requires !base.contains(new_text), new_text != old_text
{
    let fs = Fs { log_d: base, log_v: base.push(new_text), tmp: Some(new_text), tmp_flushed: true,
                  dir_v: Ptr::New, dir_d: Ptr::Old };
    assert(base.is_prefix_of(base.push(new_text)));
    assert(outcome(fs, old_text, base, new_text));
    assert(!good(old_text, new_text, false, base, new_text));
    assert(!crash_safe(fs, old_text, new_text, false));
}

// Trusted: a fresh folder with a synced log, the page holding `old`, no temp file.
#[verifier::external_body]
pub fn open_disk(dir: &str, old: &[u8]) -> (r: Real)
    ensures clean(r.view())
{
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let page = dir.join("page.md");
    std::fs::write(&page, old).unwrap();
    let log = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("log")).unwrap();
    log.sync_all().unwrap();
    Real { log, tmp: dir.join(".page.md.pile-tmp"), page, dir }
}

#[verifier::external_body]
fn report(acked: bool) {
    let text = std::fs::read_to_string("/tmp/pile-verus-bench2/page.md").unwrap();
    println!("acked: {acked}, page: {text:?}");
}

// Trusted: byte comparison.
#[verifier::external_body]
fn same(a: &[u8], b: &[u8]) -> (r: bool)
    ensures r == (a@ == b@)
{
    a == b
}

// `verus bench2_save.rs --compile` builds this; running it saves through std::fs.
fn main() {
    let old_text: &[u8] = b"old text\n";
    let new_text: &[u8] = b"new text\n";
    let mut disk = open_disk("/tmp/pile-verus-bench2", old_text);
    if !same(old_text, new_text) {
        let acked = save(&mut disk, new_text, Ghost(old_text@));
        report(acked);
    }
}

} // verus!
