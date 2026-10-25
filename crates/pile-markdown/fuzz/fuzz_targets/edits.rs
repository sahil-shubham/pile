//! A document and an edit script; after each edit the window reparse must equal a full parse (I9), with the
//! line each step names read as typed (I4′; a step that edits nothing only moves it). Inserted text is drawn from
//! Markdown's hazard tokens as well as raw strings, so edits open and close fences, lists, quotes, tables, HTML
//! blocks and definitions, and type the markers pile reads as text (W2) or holds while typed (W3, W5). Run:
//! `cd crates/pile-markdown/fuzz && cargo +nightly fuzz run edits -s none -- -max_total_time=3600`.
#![no_main]

use arbitrary::Arbitrary;
use libfuzzer_sys::fuzz_target;

const TOKENS: &[&str] = &[
    "\n", "\n\n", "\r\n", "\r", ">", "> ", "-", "- ", "* ", "1. ", "2) ", "```", "~~~", "    ", "\t", "<!--", "-->", "<div>",
    "<script>", "</script>", "<pre>", "|", "|---|", "---", "===", "#", "# ", "[a]: /u", "[a]", "[^a]", "==", "<mark>",
    "</mark>", "`", "*", "_", "~", "[", "]", "(", ")", "![[a.png]]", "https://x.y", "\\", "x", " ", "[[a|b]]", "www.x.y", "a@b.c", "[[", "]]", "![[", "\u{c}", "\u{b}",
    "$", "$$", "$x$", "$x$5", "5", "{", "}", "$$\nx\n$$", "```math\n", "<sub>", "</sub>", "<sup>", "</sup>", "<u>", "</u>", "<br>",
    "<br/>", "<img src=a.png>", "<img src=\"b\"\nwidth=3>", "- [ ]", "- [ ] ", "- [x] ", "1)", "1.", "2. ", "=", "==", "- - -",
    "***", "___", "  - ", "#\n", "-\n", ">\n", "1.\n", "```js", "+", "+ ", "######", "[ ]",
];

#[derive(Arbitrary, Debug)]
enum Piece {
    Token(u8),
    Raw(String),
}

#[derive(Arbitrary, Debug)]
struct Input {
    doc: Vec<Piece>,
    edits: Vec<(u16, u8, Vec<Piece>, Option<u16>)>,
}

fn text(pieces: &[Piece]) -> String {
    pieces
        .iter()
        .map(|p| match p {
            Piece::Token(i) => TOKENS[usize::from(*i) % TOKENS.len()].to_string(),
            Piece::Raw(s) => s.clone(),
        })
        .collect()
}

fuzz_target!(|input: Input| {
    let doc = text(&input.doc);
    let edits: Vec<(u16, u8, String, Option<u16>)> =
        input.edits.iter().take(16).map(|(at, del, ins, provisional)| (*at, *del, text(ins), *provisional)).collect();
    pile_markdown::fuzz::edits(&doc, &edits);
});
