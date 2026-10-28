# Vendored pulldown-cmark

- Upstream: https://github.com/pulldown-cmark/pulldown-cmark, crate `pulldown-cmark/`
- Commit: `953e44a496238eb5a4e5ec2d82dc37e54c970cbb` (the rev `crates/pile` uses via git)
- Licence: MIT, see `LICENSE` (upstream's, copied unchanged)

## Why

pile-markdown parses with pulldown-cmark, and needs the fix for issue #1129, which is on upstream `main` but in no
release. crates.io refuses git dependencies, so pile-markdown cannot depend on the git rev the way `crates/pile`
does, and a crash fix cannot wait for upstream's release cadence (docs/PLAN-editor.md, D23). So the parser source
lives here as the private module `crate::pulldown`, with upstream's public API unchanged inside the crate.

## Policy

Every fix made here goes upstream as a PR. When a pulldown-cmark release contains every local fix, depend on that
release and delete this directory. Keep the local changes below exhaustive and as small as possible.

## Local changes

1. Layout: `src/lib.rs` became `mod.rs`; the other `src/*.rs` were copied unchanged in name (`main.rs`, the CLI,
   was not copied). `html.rs` is compiled only under `#[cfg(test)]` (`pub mod html;`).
2. Paths: every `crate::` became `crate::pulldown::`, in code and intra-doc links (the test input string
   `[crate::g]` in `parse.rs`'s tests is untouched). Test files' `pulldown_cmark::` and `super::test_markdown_html`
   became `crate::pulldown::` / `crate::pulldown::tests::test_markdown_html`.
3. Crate-level attributes removed from `mod.rs` (invalid or meaningless in a submodule): the
   `#![warn(clippy::alloc_instead_of_core, …)]`, the `rustbuild` `cfg_attr`s, `forbid(unsafe_code)` unless `simd`,
   `#![warn(missing_debug_implementations)]`, `no_std` unless `std`; also `#[macro_use] extern crate alloc;`,
   `extern crate std;` and the no_std `compile_error!`. pile-markdown's `lib.rs` has `extern crate alloc;` so the
   `alloc::` paths resolve.
4. Feature cfgs resolved for pile's fixed build, dead branches deleted: `std` on (the `std::collections::HashMap`
   imports in `parse.rs`/`html.rs` and `html::write_html_io` are unconditional); `hashbrown` off (its imports
   removed); `serde` off (every `cfg_attr(feature = "serde", …)` in `mod.rs`, the `serde` import, and
   `strings.rs`'s `serde_impl` module removed); `simd` off (in `firstpass.rs`: the SIMD `LookupTable` struct, the
   SIMD arms of `create_lut`/`iterate_special_bytes`, and the whole `mod simd`, including its 6 x86_64-only tests,
   removed; one doc link to `simd::compute_lookup` dropped); `html` → `cfg(test)` (on the module, and the five
   `#[cfg(feature = "html")]` tests in `parse.rs` lost the now-redundant attribute).
5. Edition 2024 (the workspace edition) rejects explicit `ref` under default binding modes: `ref` removed in
   `firstpass.rs` (`ItemBody::DefinitionList(ref list_flags)`) and `strings.rs` (`Deref for CowStr`, two arms).
   Same bindings, same types.
6. Lints: `mod.rs` has one `#![allow(clippy::…)]` listing exactly the clippy lints that fire on the upstream code
   under this workspace; `lib.rs` has `#[allow(dead_code, unused_imports)]` on `mod pulldown;` because the private
   module's API is wider than pile uses.
7. Tests: upstream's integration tests moved into `tests/` as the `#[cfg(test)] mod tests;` of this module:
   `tests/lib.rs` → `tests/mod.rs` (`test_markdown_html` and `html_standardize`, `#![cfg(feature = "html")]`
   removed, `mod errors; mod html; mod doc_examples;` added), `tests/errors.rs`, `tests/html.rs` (its
   `#![cfg(feature = "html")]` removed), and every generated `tests/suite/*.rs` (spec, extensions, regression).
   `tests/serde.rs` was not brought (serde is off). `build.rs`, which regenerates the suite from `specs/`, was not
   brought: regenerate upstream and re-copy.
8. Doctests: rustdoc cannot reach a private module, so the six upstream doc examples (two in `mod.rs`, one in
   `parse.rs`'s `Parser::new_with_callbacks`, three in `html.rs`) have `ignore` fences and run instead as
   `tests/doc_examples.rs`, same inputs and assertions (the `write_html_*` results are `unwrap`ped).
9. Fix (`parse.rs`, `handle_wikilink`): after a wikilink resolves, pop the link-stack entries from its own opener
   on. An embed's `![` opener stayed on the stack, and `disable_all_links` only disables link openers, so
   `x ![[a.png]]](u)` and `[![[a.png]]](u)` became a Markdown image to `u` and the embed was lost. Found by pile's
   probe of the wikilink option (`docs/research/editor-core/parsing.md` §7.3); test
   `tests::wikilink_embed_followed_by_a_link_tail`. To go upstream.
10. Feature (`mod.rs`, `firstpass.rs`, `parse.rs`): `Options::ENABLE_GFM_AUTOLINKS`, GitHub's extended autolinks
   (`www.`, `http://`, `https://`, `ftp://`; not emails, which pile finds after parsing as cmark-gfm does). The first
   pass marks `:` after a scheme and `www.` at a boundary as `ItemBody::MaybeAutolink`; pass 1 resolves it with a
   port of cmark-gfm's `extensions/autolink.c` (`scan_gfm_autolink`, `check_domain`, `autolink_delim`, the last
   re-exported for pile's email pass) into a `LinkType::Autolink` link, refusing while a `[` is open. Matching the
   raw source in pass 1 is what keeps `_x_` inside a URL from becoming emphasis. Off by default; nothing else
   changes. Tests `tests::gfm_autolinks` (the GFM spec's non-email examples and cmark-gfm's edge cases, and a `ranges` fuzzer find kept whole in `tests/data/fuzz-ranges-1.md`: a candidate
   whose `://` lay past its block's end). For
   upstream issue #518 ("Full GFM Support").
11. Feature (`mod.rs`, `firstpass.rs`, `parse.rs`, `scanners.rs`): pile's writing rules
   (`docs/research/editor-core/writing-feel.md` §4). `Options::ENABLE_BARE_MARKERS_AS_TEXT` (W2): a line holding
   only a block marker (`#`…`######`, `-`, `*`, `+`, `>`, `1.`, `1)`; `scanners::scan_bare_marker`) opens no
   container or heading and interrupts no paragraph (a table still ends at it), so it is paragraph text; the first
   pass records each such marker it reads as text in `Allocations::bare_markers` (`OffsetIter::bare_markers`). And
   a provisional line (`Parser::new_provisional`, `Parser::new_with_broken_link_callback_provisional`, a line start;
   W3, W5): on it a setext underline, a thematic break or an opening code fence is paragraph text, an empty
   `-`/`*`/`+`/`1.`/`1)` item interrupts a paragraph, and a task box needs a space after it; `provisional_read`
   (`OffsetIter::provisional_read`) says whether any of that changed the parse. `run_first_pass` takes the line;
   `new_with_callbacks` passes none. Off by default, nothing else changes; pile-specific, not for upstream. Tests
   in `syntax/tests.rs` (`a_bare_marker_is_paragraph_text`, `the_provisional_line_reads_as_typed`, the provisional
   spec sweep) and the `parse`, `ranges` and `edits` fuzz targets.
12. Feature (`mod.rs`, `firstpass.rs`, `scanners.rs`): `Options::ENABLE_LONE_DASH_ITEMS` (W11, Sahil 2026-10-26:
   `- ` typed under a line made it a heading). A line holding one `-` and nothing after it but spaces or tabs
   (`scanners::scan_lone_dash`, after the container prefix and indent) is never a setext underline, and an empty
   `-` item interrupts a paragraph; `--` and longer and `=` still underline. Not CommonMark (there `Foo\n-` and
   `Foo\n- ` are H2s); Obsidian reads `Foo\n- ` the same way. Off by default, pile-specific, not for upstream. Tests
   `syntax/tests.rs` `a_lone_dash_is_never_a_setext_underline`.
