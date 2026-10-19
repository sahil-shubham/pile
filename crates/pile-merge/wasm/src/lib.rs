//! The engine as a web editor would link it, to measure what it adds to a page:
//! `cargo build --release --target wasm32-unknown-unknown` in this folder, then the
//! size of the repo's `target/wasm32-unknown-unknown/release/pile_merge_wasm.wasm`. It takes a batch of edits
//! (one per line: `writer seq time i|d at text`, parents the document's heads) and returns the
//! merged text's length, which is enough to keep every part of the merge in the build.

use pile_merge::{Doc, Edit, EditId, Op, Writer};

#[unsafe(no_mangle)]
pub extern "C" fn merge_lines(ptr: *const u8, len: usize) -> usize {
    // SAFETY: the caller passes a buffer it owns, of `len` bytes.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    let Ok(input) = std::str::from_utf8(bytes) else {
        return usize::MAX;
    };
    let mut doc = Doc::new();
    for line in input.lines() {
        let mut parts = line.splitn(6, ' ');
        let (Some(writer), Some(seq), Some(time), Some(kind), Some(at), Some(text)) = (
            parts.next(),
            parts.next().and_then(|s| s.parse().ok()),
            parts.next().and_then(|s| s.parse().ok()),
            parts.next(),
            parts.next().and_then(|s| s.parse().ok()),
            parts.next(),
        ) else {
            return usize::MAX;
        };
        let text = text.to_string();
        let op = if kind == "d" { Op::Delete { at, text } } else { Op::Insert { at, text } };
        let edit = Edit {
            id: EditId::new(&Writer::new(writer), seq),
            parents: doc.heads(),
            time,
            op,
        };
        if doc.merge(&[edit]).is_err() {
            return usize::MAX;
        }
    }
    doc.text().len()
}

#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let mut buf = Vec::<u8>::with_capacity(len);
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr
}
