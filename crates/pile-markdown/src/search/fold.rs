//! Folding for literal search (`e7/modes-find.md` §3.3): a copy of a piece's text with canonical equivalence
//! always folded (each character decomposed), and for a case-insensitive search case and accents folded too, with
//! a map from each folded byte back to the character it came from.

use std::sync::LazyLock;

use regex_syntax::hir::{ClassUnicode, ClassUnicodeRange};
use smallvec::SmallVec;
use unicode_normalization::char::decompose_canonical;

/// A folded copy of a text. `None` text: the text itself (an ASCII text searched with Match Case).
#[derive(Debug)]
pub(crate) struct Fold {
    text: Option<String>,
    /// For each folded byte, the start of the character in the original it came from; `None` when it's the same
    /// offset (an ASCII text).
    map: Option<Vec<u32>>,
}

/// Accents folded by find: the combining diacritical marks (U+0300–036F and their supplements and extensions).
/// Other marks (Indic vowel signs, Hebrew and Arabic points, kana voicing marks) change the letter, and stay.
pub(crate) fn is_accent(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{036F}' | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}' | '\u{20D0}'..='\u{20FF}' | '\u{FE20}'..='\u{FE2F}')
}

/// Unicode simple case folding (CaseFolding.txt's C and S mappings, what the regex crate's `(?i)` uses) as one
/// representative per equivalence class: the class's smallest lowercase member (its smallest member when it has
/// none), so an ASCII letter folds to its ASCII lowercase and `S`, `s` and `ſ` all fold to `s`. Only the characters
/// that fold elsewhere are listed, sorted. Made once from regex-syntax's table, which the regex engine links anyway.
static SIMPLE_FOLD: LazyLock<Vec<(char, char)>> = LazyLock::new(|| {
    let mut out = Vec::new();
    // Every cased character, and with it every member of a folding class, lies below U+1F000 and has a case mapping.
    for c in (0..0x1F000u32).filter_map(char::from_u32) {
        let cased = c.to_lowercase().ne(std::iter::once(c)) || c.to_uppercase().ne(std::iter::once(c));
        if !cased {
            continue;
        }
        let mut class = ClassUnicode::new([ClassUnicodeRange::new(c, c)]);
        class.case_fold_simple();
        let members: Vec<char> = class.iter().flat_map(|r| r.start()..=r.end()).collect();
        let rep = members.iter().copied().filter(|m| m.is_lowercase()).min().or_else(|| members.iter().copied().min()).unwrap_or(c);
        if rep != c {
            out.push((c, rep));
        }
    }
    out
});

/// `c` under Unicode simple case folding ([`SIMPLE_FOLD`]).
pub(crate) fn fold_case(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    let table = &*SIMPLE_FOLD;
    table.binary_search_by_key(&c, |&(from, _)| from).map_or(c, |i| table[i].1)
}

/// `c` folded: decomposed, and when `insensitive` case-folded with its accents dropped.
fn fold_char(c: char, insensitive: bool, mut f: impl FnMut(char)) {
    decompose_canonical(c, |d| {
        if !insensitive {
            f(d);
        } else if !is_accent(d) {
            f(fold_case(d));
        }
    });
}

impl Fold {
    pub(crate) fn of(text: &str, insensitive: bool) -> Fold {
        if text.is_ascii() {
            return Fold { text: insensitive.then(|| text.to_ascii_lowercase()), map: None };
        }
        let mut out = String::with_capacity(text.len());
        let mut map = Vec::with_capacity(text.len());
        for (i, c) in text.char_indices() {
            fold_char(c, insensitive, |d| {
                out.push(d);
                map.resize(out.len(), i as u32);
            });
        }
        Fold { text: Some(out), map: Some(map) }
    }

    /// The folded text, given the original.
    pub(crate) fn text<'a>(&'a self, original: &'a str) -> &'a str {
        self.text.as_deref().unwrap_or(original)
    }

    /// The original range of the folded match `from..to`, or `None` when it starts or ends inside the folding of
    /// one character. The end takes in the accents dropped after the last character.
    pub(crate) fn original(&self, from: usize, to: usize, original_len: usize, folded_len: usize) -> Option<std::ops::Range<usize>> {
        let Some(map) = &self.map else { return Some(from..to) };
        let at = |i: usize| map[i] as usize;
        if from > 0 && at(from - 1) == at(from) || to < folded_len && at(to) == at(to - 1) {
            return None;
        }
        Some(at(from)..if to < folded_len { at(to) } else { original_len })
    }
}

/// `text` folded as a query: decomposed, and when `insensitive` case-folded without accents.
pub(crate) fn fold_query(text: &str, insensitive: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        fold_char(c, insensitive, |d| out.push(d));
    }
    out
}

/// A base character, case-folded, with the accents on it, in canonical order.
pub(crate) type Cluster = (char, SmallVec<[char; 2]>);

/// `text` as clusters, for checking accents after a match is found without them.
pub(crate) fn clusters(text: &str) -> Vec<Cluster> {
    let mut out: Vec<Cluster> = Vec::new();
    for c in text.chars() {
        decompose_canonical(c, |d| {
            if is_accent(d) {
                if let Some(last) = out.last_mut() {
                    last.1.push(d);
                }
            } else {
                out.push((fold_case(d), SmallVec::new()));
            }
        });
    }
    out
}

/// Whether any cluster carries an accent.
pub(crate) fn has_accents(clusters: &[Cluster]) -> bool {
    clusters.iter().any(|c| !c.1.is_empty())
}
