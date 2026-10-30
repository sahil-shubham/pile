//! A segment open for appending, whose lines go in whole or not at all, proved with Verus
//! (`scripts/check-verus.sh`): a write that fails part way would otherwise leave a torn line that
//! the next record joins, and reading stops at it.
//!
//! Proved, for any line and any failures of the file's writes and cuts (`Segment::append`): the
//! segment's whole lines (`Segment::whole`) gain exactly the line when it succeeds, nothing when it
//! fails, and after a success the file holds nothing past them; so a failed append never joins the
//! next line (G1, G3 in `docs/PLAN-guarantees.md`).
//!
//! Trusted, checked by a property test (`tests::a_file_sink_does_what_its_spec_says`): what the
//! file's `len`, `set_len` and `write_all` do (`Sink`'s `ensures` for `File`).

use std::io;

use vstd::prelude::*;

use crate::disk::{File, FileOps};

verus! {

#[cfg(verus_keep_ghost)]
#[verifier::external_type_specification]
#[verifier::external_body]
pub struct ExIoError(io::Error);

// `disk::File` in pile's build (`disk::Real`); the simulation's in tests, which Verus doesn't build.
#[cfg(verus_keep_ghost)]
#[verifier::external_type_specification]
#[verifier::external_body]
pub struct ExFile(std::fs::File);

/// What a segment appends to: its file, or in tests one that fails part way.
pub(crate) trait Sink: Sized {
    /// What the file holds.
    spec fn bytes(&self) -> Seq<u8>;

    fn len(&self) -> (r: io::Result<u64>)
        ensures
            r matches Ok(n) ==> n == self.bytes().len(),
    ;

    /// Cuts the file back to `len` bytes; a failed cut leaves it as it was.
    fn set_len(&mut self, len: u64) -> (r: io::Result<()>)
        ensures
            r is Ok && len <= old(self).bytes().len() ==> final(self).bytes() == old(self).bytes().take(
                len as int,
            ),
            r is Err ==> final(self).bytes() == old(self).bytes(),
    ;

    /// Appends `buf`; a failed write may have appended any part of it.
    fn write_all(&mut self, buf: &[u8]) -> (r: io::Result<()>)
        ensures
            r is Ok ==> final(self).bytes() == old(self).bytes() + buf@,
            r is Err ==> exists|k: int|
                0 <= k <= buf@.len() && final(self).bytes() == old(self).bytes() + #[trigger] buf@.take(
                    k,
                ),
    ;
}

/// Trusted: the file system does what `Sink` says (`tests::a_file_sink_does_what_its_spec_says`).
impl Sink for File {
    uninterp spec fn bytes(&self) -> Seq<u8>;

    #[verifier::external_body]
    fn len(&self) -> (r: io::Result<u64>) {
        Ok(self.meta()?.len)
    }

    #[verifier::external_body]
    fn set_len(&mut self, len: u64) -> (r: io::Result<()>) {
        FileOps::set_len(self, len)
    }

    #[verifier::external_body]
    fn write_all(&mut self, buf: &[u8]) -> (r: io::Result<()>) {
        io::Write::write_all(self, buf)
    }
}

pub(crate) struct Segment<F = File> {
    pub(crate) file: F,
    /// Where the file must be cut back to before the next line: a failed write left part of a line
    /// after it, and cutting that off failed too.
    pub(crate) torn: Option<u64>,
}

impl<F: Sink> Segment<F> {
    /// A cut left to make is within the file.
    pub(crate) open spec fn wf(&self) -> bool {
        self.torn matches Some(t) ==> t <= self.file.bytes().len()
    }

    /// The segment's whole lines: the file, but for a torn line left to cut off.
    pub(crate) open spec fn whole(&self) -> Seq<u8> {
        match self.torn {
            Some(t) => self.file.bytes().take(t as int),
            None => self.file.bytes(),
        }
    }

    pub(crate) fn new(file: F) -> (s: Segment<F>)
        ensures
            s.wf(),
            s.whole() == file.bytes(),
    {
        Segment { file, torn: None }
    }

    /// Appends `line` whole, or fails leaving the file as it was before it (cut back at once, or
    /// before the next line when cutting fails).
    pub(crate) fn append(&mut self, line: &[u8]) -> (r: io::Result<()>)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            r is Ok ==> final(self).whole() == old(self).whole() + line@ && final(self).file.bytes()
                == final(self).whole(),
            r is Err ==> final(self).whole() == old(self).whole(),
    {
        if let Some(len) = self.torn {
            self.file.set_len(len)?;
            self.torn = None;
        }
        let len = self.file.len()?;
        let ghost before = self.file.bytes();
        if let Err(error) = self.file.write_all(line) {
            proof {
                let k = choose|k: int|
                    0 <= k <= line@.len() && self.file.bytes() == before + #[trigger] line@.take(k);
                assert(self.file.bytes().take(len as int) =~= before);
            }
            // Injected bug: a torn line that couldn't be cut off is forgotten, and the next line
            // joins it.
            #[cfg(not(verus_bug_append_keeps_torn))]
            if self.file.set_len(len).is_err() {
                self.torn = Some(len);
            }
            #[cfg(verus_bug_append_keeps_torn)]
            let _ = self.file.set_len(len);
            return Err(error);
        }
        Ok(())
    }
}

} // verus!

#[cfg(test)]
mod tests {
    use std::io;
    use std::path::Path;

    use proptest::prelude::*;

    use super::*;
    use crate::disk::{self, Open};

    #[derive(Clone, Debug)]
    enum Step {
        Len,
        /// A length up to the file's, as a fraction of it.
        SetLen(u8),
        Write(Vec<u8>),
    }

    fn step() -> impl Strategy<Value = Step> {
        prop_oneof![
            Just(Step::Len),
            any::<u8>().prop_map(Step::SetLen),
            proptest::collection::vec(any::<u8>(), 0..64).prop_map(Step::Write),
        ]
    }

    /// Runs `steps` on the segment file at `path` as `DocLog` opens one (appending), checking
    /// each against `Sink`'s `ensures`.
    fn check(path: &Path, steps: &[Step]) -> Result<(), TestCaseError> {
        let mut file = disk::open(path, &Open::write().append().create_new()).unwrap();
        let read = || disk::read(path).unwrap();
        for step in steps {
            let before = read();
            match step {
                Step::Len => {
                    if let Ok(n) = Sink::len(&file) {
                        prop_assert_eq!(n, before.len() as u64);
                    }
                }
                Step::SetLen(f) => {
                    let len = (before.len() * usize::from(*f) / 255) as u64;
                    match Sink::set_len(&mut file, len) {
                        Ok(()) => prop_assert_eq!(read(), &before[..len as usize]),
                        Err(_) => prop_assert_eq!(read(), before),
                    }
                }
                Step::Write(buf) => {
                    let ok = Sink::write_all(&mut file, buf).is_ok();
                    let after = read();
                    prop_assert!(after.starts_with(&before));
                    let added = &after[before.len()..];
                    if ok {
                        prop_assert_eq!(added, &buf[..]);
                    } else {
                        prop_assert!(buf.starts_with(added));
                    }
                }
            }
        }
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]

        /// `Sink`'s `ensures` for a file, which the proof of `Segment::append` trusts: on a real
        /// file, and on the simulated disk with its writes, cuts and sizes failing at random.
        #[test]
        fn a_file_sink_does_what_its_spec_says(
            steps in proptest::collection::vec(step(), 0..24),
            fails in proptest::collection::vec(any::<bool>(), 24),
        ) {
            let dir = tempfile::tempdir().unwrap();
            check(&dir.path().join("2026-10-30.log"), &steps)?;

            let sim = disk::sim::Sim::new();
            let path = sim.root().join("2026-10-30.log");
            let mut fails = fails.into_iter().cycle();
            sim.fail_when(move |step| {
                use disk::sim::Op;
                let fallible = matches!(step.op, Op::Write | Op::SetLen | Op::FileStat);
                (fallible && fails.next().unwrap_or(false)).then_some(io::ErrorKind::Other)
            });
            check(&path, &steps)?;
        }
    }
}
