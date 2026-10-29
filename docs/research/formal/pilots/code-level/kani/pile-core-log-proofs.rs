//! Kani harnesses on the log's line encoding, scanning and appending
//! (`docs/research/formal/code-level.md`). They call `log.rs`'s private functions, so they ran
//! inside `pile-core` as `crates/pile-core/src/log/proofs.rs`, behind `#[cfg(kani)] mod proofs;`
//! at the end of `log.rs`: `cargo kani -p pile-core -Z stubbing`. Kept here as the pilot's record.

use std::cell::RefCell;
use std::io::{self, Write};

use super::*;

/// CRC-32C (Castagnoli), bit by bit: what `crc32c::crc32c` computes, without its CPU-feature
/// check (`is_aarch64_feature_detected!` reads `sysctlbyname`, a C call Kani can't follow).
/// The harnesses need a checksum that's a function of the bytes, not this particular one.
fn crc32c_bitwise(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0x82f6_3b78 } else { crc >> 1 };
        }
    }
    !crc
}

/// A short string of any UTF-8 (control characters, quotes, newlines and backslashes included):
/// what an edit's text or a path can hold.
fn any_text<const N: usize>() -> String {
    let bytes: [u8; N] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= N);
    let text = std::str::from_utf8(&bytes[..len]);
    kani::assume(text.is_ok());
    text.unwrap().to_owned()
}

fn any_record() -> Record {
    let t = String::from("t");
    match kani::any::<u8>() % 3 {
        0 => Record::Open { s: kani::any(), t, h: any_text::<2>() },
        1 => Record::Edit {
            s: kani::any(),
            t: t.clone(),
            t0: t,
            src: Src::Key,
            ops: vec![Op::replace(kani::any(), kani::any(), any_text::<2>())],
            h: String::new(),
        },
        _ => Record::Move { s: kani::any(), t, from: any_text::<2>(), to: String::new() },
    }
}

/// L1 (G1, G3): a record's line is one line, and reads back as the record. Any sequence
/// number, any text in it (a newline in the text is escaped, so it can't split the line).
#[kani::proof]
#[kani::stub(crc32c::crc32c, crc32c_bitwise)]
#[kani::unwind(130)]
fn a_record_is_one_line_and_reads_back() {
    let record = any_record();
    let line = encode(&record);
    assert_eq!(line.last(), Some(&b'\n'));
    assert!(!line[..line.len() - 1].contains(&b'\n'));
    assert_eq!(decode(&line[..line.len() - 1]), Some(record));
}

/// Two whole lines, as `DocLog::write` appends them.
fn two_lines() -> (Vec<u8>, usize) {
    let first = encode(&Record::Open { s: kani::any(), t: "t".into(), h: String::new() });
    let second = encode(&Record::Close { s: kani::any(), t: "t".into(), h: String::new() });
    let boundary = first.len();
    let mut bytes = first;
    bytes.extend_from_slice(&second);
    (bytes, boundary)
}

/// L2 (G1, G3): every record whose line was written whole is read back, in order; a write cut
/// off anywhere (a power cut) leaves a torn tail that is cut exactly at the end of the last
/// whole record, never before it.
#[kani::proof]
#[kani::stub(crc32c::crc32c, crc32c_bitwise)]
#[kani::unwind(140)]
fn a_torn_tail_is_cut_at_the_last_whole_record() {
    let (bytes, boundary) = two_lines();
    let cut: usize = kani::any();
    kani::assume(cut <= bytes.len());
    let scanned = scan(&bytes[..cut]);
    let whole = if cut == bytes.len() { 2 } else if cut >= boundary { 1 } else { 0 };
    let good = [0, boundary, bytes.len()][whole];
    assert_eq!(scanned.records.len(), whole);
    assert_eq!(scanned.good_len, good);
    assert_eq!(scanned.ends.last().copied().unwrap_or(0), good);
    let damage = if cut == good { Damage::None } else { Damage::TornTail };
    assert_eq!(scanned.damage, damage);
}

/// L3 (G3): any bytes at all scan without a panic, and what's kept is whole verified lines:
/// `good_len` is where the last record's line ends, and every record kept decodes from it.
#[kani::proof]
#[kani::stub(crc32c::crc32c, crc32c_bitwise)]
#[kani::unwind(20)]
fn any_bytes_scan_to_whole_records() {
    let bytes: [u8; 18] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= bytes.len());
    let bytes = &bytes[..len];
    let scanned = scan(bytes);
    assert!(scanned.good_len <= bytes.len());
    assert_eq!(scanned.ends.len(), scanned.records.len());
    assert_eq!(scanned.ends.last().copied().unwrap_or(0), scanned.good_len);
    if scanned.good_len > 0 {
        assert_eq!(bytes[scanned.good_len - 1], b'\n');
    }
    if scanned.damage == Damage::None {
        assert_eq!(scanned.good_len, bytes.len());
    }
}

/// A file that takes `room` more bytes before a write fails part way, and whose cutting back
/// fails when `cuts` is false: the disk as a `Segment` sees it.
struct Disk {
    bytes: RefCell<Vec<u8>>,
    room: usize,
    cuts: bool,
}

impl Write for Disk {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.room == 0 {
            return Err(io::Error::other("disk full"));
        }
        let n = buf.len().min(self.room).min(kani::any::<usize>().max(1));
        self.room -= n;
        self.bytes.borrow_mut().extend_from_slice(&buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Sink for Disk {
    fn len(&self) -> io::Result<u64> {
        Ok(self.bytes.borrow().len() as u64)
    }

    fn set_len(&self, len: u64) -> io::Result<()> {
        if !self.cuts {
            return Err(io::Error::other("can't cut"));
        }
        self.bytes.borrow_mut().truncate(len as usize);
        Ok(())
    }
}

/// L4 (G1, G3): lines go in whole or not at all. Over two appends, each of which may fail part
/// way (any short writes, then a full disk) and whose cutting back may fail too, an append that
/// succeeds leaves the file holding exactly the lines that succeeded, in order: a failed one
/// never joins the next.
#[kani::proof]
#[kani::unwind(6)]
fn appends_go_in_whole_or_not_at_all() {
    const LINES: [&[u8]; 2] = [b"a\n", b"b\n"];
    let mut segment = Segment::new(Disk { bytes: RefCell::new(Vec::new()), room: 0, cuts: true });
    let mut done: Vec<u8> = Vec::new();
    for line in LINES {
        let room: u8 = kani::any();
        kani::assume(room <= 3);
        segment.file.room = usize::from(room);
        segment.file.cuts = kani::any();
        if segment.append(line).is_ok() {
            done.extend_from_slice(line);
            assert_eq!(*segment.file.bytes.borrow(), done);
        } else {
            // The file is what it was, or that plus a torn part `Segment` remembers to cut.
            let bytes = segment.file.bytes.borrow();
            assert!(bytes.starts_with(&done));
            assert!(bytes.len() == done.len() || segment.torn == Some(done.len() as u64));
        }
    }
}
