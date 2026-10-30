//! What a power cut can leave of a save, as Verus specifications: the crash model `order`'s proofs
//! are against (the one `specs/save.qnt` and the simulated disk, `disk::sim`, use). Ghost: a
//! normal build erases all of it.

use vstd::prelude::*;

verus! {
/// What the page's name points at.
#[cfg(verus_keep_ghost)]
pub(crate) enum Ptr {
    /// What was there before the save: a file, or nothing.
    Old,
    /// The new file, written under its temp name.
    New,
    /// A file made at the page's name and filled by copying the new one (`rename_new`'s last
    /// resort).
    Copy,
}

/// What a power cut can leave, as far as a save is concerned.
#[cfg(verus_keep_ghost)]
pub(crate) struct Fs {
    /// The text being saved.
    pub(crate) text: Seq<u8>,
    /// The log holds `text`: written, and flushed.
    pub(crate) logged_v: bool,
    pub(crate) logged_d: bool,
    /// The new file's bytes, and whether they're flushed.
    pub(crate) new: Seq<u8>,
    pub(crate) new_flushed: bool,
    /// The copy's bytes, whether they're flushed, and whether one was made.
    pub(crate) copy: Seq<u8>,
    pub(crate) copy_flushed: bool,
    pub(crate) copied: bool,
    /// What the page's name points at now, and after a power cut once its folder is flushed.
    pub(crate) dir_v: Ptr,
    pub(crate) dir_d: Ptr,
}

/// The page after a power cut.
#[cfg(verus_keep_ghost)]
pub(crate) enum Page {
    Old,
    Bytes(Seq<u8>),
}

/// The page a power cut can leave when the name points at `p`.
pub(crate) open spec fn holds(fs: Fs, p: Ptr, page: Page) -> bool {
    match p {
        Ptr::Old => page is Old,
        Ptr::New => page matches Page::Bytes(b) && if fs.new_flushed {
            b == fs.new
        } else {
            b.is_prefix_of(fs.new)
        },
        Ptr::Copy => page matches Page::Bytes(b) && if fs.copy_flushed {
            b == fs.copy
        } else {
            b.is_prefix_of(fs.copy)
        },
    }
}

/// Every (log holds the text, page) a power cut in state `fs` can leave.
pub(crate) open spec fn outcome(fs: Fs, logged: bool, page: Page) -> bool {
    &&& fs.logged_d ==> logged
    &&& logged ==> fs.logged_v
    &&& holds(fs, fs.dir_d, page) || holds(fs, fs.dir_v, page)
}

/// The one exception: part of the text in a copy `rename_new` made where nothing was.
pub(crate) open spec fn torn_copy(fs: Fs, page: Page) -> bool {
    fs.copied && (page matches Page::Bytes(b) && b.is_prefix_of(fs.text))
}

/// After recovery: the page is what it was or the new text, never a mix; the new text only
/// once the log has it; once acknowledged, the new text.
pub(crate) open spec fn good(fs: Fs, acked: bool, logged: bool, page: Page) -> bool {
    &&& page is Old || page == Page::Bytes(fs.text) || torn_copy(fs, page)
    &&& page == Page::Bytes(fs.text) ==> logged
    &&& acked ==> page == Page::Bytes(fs.text)
}

pub(crate) open spec fn crash_safe(fs: Fs, acked: bool) -> bool {
    forall|logged: bool, page: Page| #[trigger] outcome(fs, logged, page) ==> good(fs, acked, logged, page)
}

/// Where a save starts: nothing written yet, the name pointing at what was there, the text
/// written to the log (or needing no log).
pub(crate) open spec fn start(fs: Fs, text: Seq<u8>) -> bool {
    &&& fs.text == text
    &&& fs.logged_v
    &&& fs.dir_v is Old
    &&& fs.dir_d is Old
    &&& !fs.copied
}

/// `g` is `f` with only the new file changed.
pub(crate) open spec fn only_new(f: Fs, g: Fs) -> bool {
    g == Fs { new: g.new, new_flushed: g.new_flushed, ..f }
}

/// A pointer is safe to leave to a power cut: to what was there, to the whole text flushed, or
/// to a copy of part of it being made.
pub(crate) open spec fn safe_ptr(fs: Fs, p: Ptr) -> bool {
    match p {
        Ptr::Old => true,
        Ptr::New => fs.logged_d && fs.new_flushed && fs.new == fs.text,
        Ptr::Copy => fs.logged_d && fs.copied && fs.copy.is_prefix_of(fs.text) && (fs.copy_flushed
            ==> fs.copy == fs.text),
    }
}

/// The name points at the whole text, flushed, for good.
pub(crate) open spec fn durable(fs: Fs) -> bool {
    &&& fs.dir_d == fs.dir_v
    &&& match fs.dir_v {
        Ptr::Old => false,
        Ptr::New => fs.new_flushed && fs.new == fs.text,
        Ptr::Copy => fs.copy_flushed && fs.copy == fs.text,
    }
}

/// The name points at the whole text, flushed; once the folder is flushed, it's `durable`.
pub(crate) open spec fn installed(fs: Fs) -> bool {
    &&& fs.logged_d
    &&& safe_ptr(fs, fs.dir_d)
    &&& match fs.dir_v {
        Ptr::Old => false,
        Ptr::New => fs.new_flushed && fs.new == fs.text,
        Ptr::Copy => fs.copied && fs.copy_flushed && fs.copy == fs.text,
    }
}

/// Safe pointers make a state crash-safe; a durable one makes it safe to acknowledge.
pub(crate) broadcast proof fn lemma_safe(fs: Fs, acked: bool)
    requires
        safe_ptr(fs, fs.dir_v),
        safe_ptr(fs, fs.dir_d),
        acked ==> durable(fs),
    ensures
        #[trigger] crash_safe(fs, acked),
{
    assert forall|logged: bool, page: Page| #[trigger] outcome(fs, logged, page) implies good(
        fs,
        acked,
        logged,
        page,
    ) by {
        if fs.copied && !fs.copy_flushed {
            if let Page::Bytes(b) = page {
                if holds(fs, Ptr::Copy, page) && fs.copy.is_prefix_of(fs.text) {
                    assert(b =~= fs.text.subrange(0, b.len() as int)) by {
                        assert forall|i: int| 0 <= i < b.len() implies #[trigger] b[i] == fs.text[i] by {
                            assert(b[i] == fs.copy.subrange(0, b.len() as int)[i]);
                            assert(fs.copy[i] == fs.text.subrange(0, fs.copy.len() as int)[i]);
                        }
                    }
                }
            }
        }
        if page == Page::Bytes(fs.text) && !(holds(fs, Ptr::Old, page)) {
            assert(fs.logged_d);
        }
    }
}
} // verus!
