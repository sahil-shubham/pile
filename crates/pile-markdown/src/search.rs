//! Find and replace (E7, `research/editor-core/e7/modes-find.md` §3): pure and `Send`, so the editor searches off
//! the UI thread over a snapshot.
//!
//! **What is searched.** On the page, what the page shows ([`BlockText`]): markers are transparent, so "bold text"
//! finds `**bold** text`; container prefixes, fence lines, delimiter rows, setext underlines and task boxes are left
//! out; link and image destinations and formulas' TeX are searchable as hidden pieces of their own; a formula shows
//! as U+FFFC in the visible text; a soft break shows as `\n`, or as a space where [`LineBreaks::Joined`] joins a
//! paragraph. A match never crosses a leaf block, a table cell, or between visible and hidden text. In source mode
//! (and in a document left unparsed) the bytes, block by block. A folded frontmatter is never searched (D26).
//!
//! **Matching** ([`SearchQuery`]): literal and case-insensitive by default, with Match Case, Whole Word (the word
//! boundaries ⌥→ uses) and Regex. Accents fold one way by default ([`Accents::Folded`]); canonically equivalent
//! text (precomposed or decomposed) always matches. Match Case makes case and accents exact.
//!
//! **Replacing** ([`replace`], [`replace_all`]): the replacement takes the place and style of the match's first
//! character; the rest of the match's visible text goes; markers and hidden content in it stay, unless a span is
//! left with no visible text, which goes whole. One transaction ([`Input::Replace`](crate::Input::Replace)), one
//! undo step; no byte outside a match's range, widened only over hidden syntax of an emptied span, changes (I1).

mod fold;
mod replace;
mod text;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use memchr::memmem;

use crate::commands::words::WordBreaker;
use crate::decoration::LineBreaks;
use crate::state::{Config, EditorState};
use crate::syntax::{BlockData, BlockId};

pub use replace::{replace, replace_all};
pub use text::{BlockText, FORMULA, Piece, PieceKind};

use fold::{Cluster, Fold, clusters, fold_query, has_accents};

/// How accents fold in a case-insensitive literal search (Match Case always matches them exactly).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Accents {
    /// Safari's: a letter typed without an accent finds it with any; a letter typed with one finds only that
    /// accent ("cafe" finds "café"; "café" doesn't find "cafe").
    #[default]
    Folded,
    /// Chrome's: accents ignored both ways ("café" finds "cafe" too).
    Ignored,
    /// Typora's and Zed's: accents must match.
    Exact,
}

/// What to find, and how.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct SearchQuery {
    pub text: String,
    /// A regular expression (the `regex` crate's syntax), run multi-line; replacements expand `$1` and `${name}`.
    pub regex: bool,
    pub match_case: bool,
    /// A match starts and ends on word boundaries, the ones ⌥→ stops at (UAX #29 by default).
    pub whole_word: bool,
    pub accents: Accents,
}

impl SearchQuery {
    /// A literal, case-insensitive query.
    pub fn new(text: impl Into<String>) -> SearchQuery {
        SearchQuery { text: text.into(), ..SearchQuery::default() }
    }
}

/// Why a query finds nothing without searching.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchError {
    /// The query is empty, or only accents that fold away.
    Empty,
    /// The regular expression doesn't parse: the message to show.
    Regex(String),
}

impl fmt::Display for SearchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SearchError::Empty => f.write_str("empty query"),
            SearchError::Regex(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for SearchError {}

/// What the search text is made from: the page's display or the source, and how soft breaks show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SearchOptions {
    pub source: bool,
    pub line_breaks: LineBreaks,
}

impl SearchOptions {
    /// What `config` shows: the source in source mode or unparsed, else the page with its line breaks.
    pub fn of(config: &Config) -> SearchOptions {
        SearchOptions { source: config.shows_source(), line_breaks: config.shown_line_breaks() }
    }
}

enum Kind {
    Literal {
        finder: memmem::Finder<'static>,
        len: usize,
        insensitive: bool,
        /// The query's clusters when its accents must be checked after a match (they fold away in the search).
        accents: Option<(Vec<Cluster>, Accents)>,
    },
    Regex(regex::Regex),
}

/// A compiled query. Cheap to share across threads.
pub struct Matcher {
    query: SearchQuery,
    kind: Kind,
    words: Arc<dyn WordBreaker>,
}

impl fmt::Debug for Matcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Matcher").field("query", &self.query).finish_non_exhaustive()
    }
}

impl Matcher {
    /// Compiles `query`; whole words are found by `words` (the state's [`Config::words`]).
    pub fn new(query: &SearchQuery, words: Arc<dyn WordBreaker>) -> Result<Matcher, SearchError> {
        if query.text.is_empty() {
            return Err(SearchError::Empty);
        }
        let kind = if query.regex {
            let regex = regex::RegexBuilder::new(&query.text)
                .case_insensitive(!query.match_case)
                .multi_line(true)
                .build()
                .map_err(|e| SearchError::Regex(e.to_string()))?;
            Kind::Regex(regex)
        } else {
            let insensitive = !query.match_case;
            let folded = fold_query(&query.text, insensitive);
            if folded.is_empty() {
                return Err(SearchError::Empty);
            }
            let accents = match (insensitive, query.accents) {
                (false, _) | (true, Accents::Ignored) => None,
                (true, mode) => {
                    let clusters = clusters(&query.text);
                    (mode == Accents::Exact || has_accents(&clusters)).then_some((clusters, mode))
                }
            };
            Kind::Literal { finder: memmem::Finder::new(folded.as_bytes()).into_owned(), len: folded.len(), insensitive, accents }
        };
        Ok(Matcher { query: query.clone(), kind, words })
    }

    /// [`Matcher::new`] with the state's word boundaries.
    pub fn for_state(query: &SearchQuery, state: &EditorState) -> Result<Matcher, SearchError> {
        Matcher::new(query, state.config().words.clone())
    }

    pub fn query(&self) -> &SearchQuery {
        &self.query
    }

    /// The matches in `piece`, as ranges of its text, in order, never overlapping or empty.
    pub fn find_in(&self, piece: &Piece) -> Vec<Range<usize>> {
        let text = piece.text();
        let mut out = Vec::new();
        let mut bounds: Option<Vec<usize>> = None;
        let mut whole = |r: &Range<usize>| {
            if !self.query.whole_word {
                return true;
            }
            let bounds = bounds.get_or_insert_with(|| {
                let mut b: Vec<usize> = self.words.motion_segments(text).into_iter().map(|s| s.start).collect();
                b.push(text.len());
                b
            });
            bounds.binary_search(&r.start).is_ok() && bounds.binary_search(&r.end).is_ok()
        };
        match &self.kind {
            Kind::Regex(regex) => {
                out.extend(regex.find_iter(text).map(|m| m.range()).filter(|r| !r.is_empty() && whole(r)));
            }
            Kind::Literal { finder, len, insensitive, accents } => {
                let fold = piece.folds[usize::from(!*insensitive)].get_or_init(|| Fold::of(text, *insensitive));
                let hay = fold.text(text);
                let mut pos = 0;
                while let Some(i) = finder.find(&hay.as_bytes()[pos..]) {
                    let (from, to) = (pos + i, pos + i + len);
                    let found = fold.original(from, to, text.len(), hay.len()).filter(|r| {
                        accents.as_ref().is_none_or(|(want, mode)| accents_match(want, *mode, &text[r.clone()])) && whole(r)
                    });
                    match found {
                        Some(r) => {
                            out.push(r);
                            pos = to;
                        }
                        None => pos = from + hay[from..].chars().next().map_or(1, char::len_utf8),
                    }
                    if pos >= hay.len() {
                        break;
                    }
                }
            }
        }
        out
    }

    /// The text replacing the match `range` of `piece`'s text: `replacement`, with `$1` and `${name}` expanded
    /// for a regex.
    pub fn expand(&self, piece: &Piece, range: Range<usize>, replacement: &str) -> String {
        match &self.kind {
            Kind::Regex(regex) => match regex.captures_at(piece.text(), range.start) {
                Some(caps) if caps.get(0).is_some_and(|m| m.range() == range) => {
                    let mut out = String::new();
                    caps.expand(replacement, &mut out);
                    out
                }
                _ => replacement.to_string(),
            },
            Kind::Literal { .. } => replacement.to_string(),
        }
    }
}

/// Whether the accents of the found text `found` agree with the query's under `mode`.
fn accents_match(want: &[Cluster], mode: Accents, found: &str) -> bool {
    let got = clusters(found);
    want.len() == got.len()
        && want.iter().zip(&got).all(|(w, g)| match mode {
            Accents::Folded => w.1.is_empty() || w.1 == g.1,
            Accents::Exact => w.1 == g.1,
            Accents::Ignored => true,
        })
}

/// A match in the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    /// The source from the match's first character to its last.
    pub range: Range<usize>,
    /// In hidden content (a destination or a formula's TeX): highlighted on its owner's visible text.
    pub hidden: bool,
    /// For a hidden match, the link, image or formula whose render shows it.
    pub owner: Option<Range<usize>>,
    /// The index's block, the piece in it, and the match in the piece's text.
    pub(crate) at: (usize, usize, Range<usize>),
}

/// One block's search text in an index, with what it was made from.
#[derive(Clone, Debug)]
struct Indexed {
    start: usize,
    len: usize,
    id: BlockId,
    data: Arc<BlockData>,
    text: Arc<BlockText>,
}

/// The search text of a whole document: per block, cached across edits by the block (§3.6): a block keeps its
/// search text while its id and length are the same and its parse is shared, or equal with the same bytes (the
/// block before an edited one is re-emitted by the reparse), so after an edit only the changed blocks are made
/// again.
#[derive(Clone, Debug)]
pub struct SearchIndex {
    options: SearchOptions,
    blocks: Vec<Indexed>,
    /// Matches before this are in the folded frontmatter.
    page_start: usize,
}

impl SearchIndex {
    /// The search text of `state`'s document.
    pub fn new(state: &EditorState) -> SearchIndex {
        SearchIndex::make(state, None)
    }

    /// The search text of `state`'s document, reusing this index's blocks that weren't changed since.
    pub fn update(&self, state: &EditorState) -> SearchIndex {
        SearchIndex::make(state, Some(self))
    }

    fn make(state: &EditorState, old: Option<&SearchIndex>) -> SearchIndex {
        let options = SearchOptions::of(state.config());
        let old = old.filter(|old| old.options == options);
        let reuse: HashMap<BlockId, &Indexed> = old.map(|old| old.blocks.iter().map(|b| (b.id, b)).collect()).unwrap_or_default();
        let doc = state.doc();
        let page_start = state.fold().map_or(0, |f| f.end);
        let mut blocks = Vec::with_capacity(state.syntax().len_blocks());
        for (start, block) in state.syntax().blocks() {
            if start + block.len() <= page_start && !block.is_empty() {
                continue;
            }
            let data = block.shared_data();
            // A block whose parse is still shared wasn't in any reparse window since, so its bytes are the ones
            // its search text was made from (every changed byte is reparsed, I9). One whose parse is equal but
            // new (the block before an edit, re-emitted) may differ in bytes the parse's hash leaves out, such as
            // trailing whitespace: its bytes are hashed and compared.
            let cached = reuse.get(&block.id()).filter(|b| {
                b.len == block.len()
                    && (Arc::ptr_eq(&b.data, data)
                        || *b.data == **data && b.text.source_hash == text::source_hash(&doc.slice_to_string(start..start + block.len())))
            });
            let text = match cached {
                Some(b) => b.text.clone(),
                None => Arc::new(BlockText::build(doc, start, block, options)),
            };
            blocks.push(Indexed { start, len: block.len(), id: block.id(), data: data.clone(), text });
        }
        SearchIndex { options, blocks, page_start }
    }

    pub fn options(&self) -> SearchOptions {
        self.options
    }

    /// Every block's start and search text, in order (a folded frontmatter's block left out).
    pub fn blocks(&self) -> impl Iterator<Item = (usize, &BlockText)> + '_ {
        self.blocks.iter().map(|b| (b.start, &*b.text))
    }

    /// Every match, in document order.
    pub fn matches<'a>(&'a self, matcher: &'a Matcher) -> impl Iterator<Item = Match> + 'a {
        self.matches_from(matcher, 0)
    }

    /// The matches starting at or after `pos`, in document order: with [`SearchIndex::matches`] before it, a search
    /// that wraps, or that goes on past a cap.
    pub fn matches_from<'a>(&'a self, matcher: &'a Matcher, pos: usize) -> impl Iterator<Item = Match> + 'a {
        let first = self.blocks.partition_point(|b| b.start + b.len <= pos);
        let min = pos.max(self.page_start);
        (first..self.blocks.len()).flat_map(move |i| self.block_matches(matcher, i).into_iter().filter(move |m| m.range.start >= min))
    }

    /// The matches in block `i` of the index, in order.
    fn block_matches(&self, matcher: &Matcher, i: usize) -> Vec<Match> {
        let block = &self.blocks[i];
        let mut out: Vec<Match> = Vec::new();
        for (p, piece) in block.text.pieces().iter().enumerate() {
            for d in matcher.find_in(piece) {
                let r = piece.to_source(d.clone());
                out.push(Match {
                    range: block.start + r.start..block.start + r.end,
                    hidden: piece.is_hidden(),
                    owner: piece.owner().map(|o| block.start + o.start..block.start + o.end),
                    at: (i, p, d),
                });
            }
        }
        out.sort_by_key(|m| (m.range.start, m.hidden));
        out
    }

    /// The piece a match was found in, and the match's display range in it.
    pub fn piece_of(&self, m: &Match) -> Option<(&Piece, Range<usize>)> {
        let (b, p, d) = &m.at;
        Some((self.blocks.get(*b)?.text.pieces().get(*p)?, d.clone()))
    }

    /// The text a match found, as the page shows it.
    pub fn matched_text(&self, m: &Match) -> Option<&str> {
        self.piece_of(m).map(|(piece, d)| &piece.text()[d])
    }

    /// Where block `i` of the index starts.
    pub(crate) fn block_start(&self, i: usize) -> usize {
        self.blocks[i].start
    }
}
