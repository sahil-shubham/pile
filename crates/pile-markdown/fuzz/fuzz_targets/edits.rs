//! A document and an edit script; after each edit the window reparse must equal a full parse (I9). Inserted
//! text is drawn from Markdown's hazard tokens as well as raw strings, so edits open and close fences, lists,
//! quotes, tables, HTML blocks and definitions. Run:
//! `cd crates/pile-markdown/fuzz && cargo +nightly fuzz run edits -s none -- -max_total_time=3600`.
#![no_main]

use arbitrary::Arbitrary;
use libfuzzer_sys::fuzz_target;

const TOKENS: &[&str] = &[
    "\n", "\n\n", "\r\n", "\r", ">", "> ", "-", "- ", "* ", "1. ", "2) ", "```", "~~~", "    ", "\t", "<!--", "-->", "<div>",
    "<script>", "</script>", "<pre>", "|", "|---|", "---", "===", "#", "# ", "[a]: /u", "[a]", "[^a]", "==", "<mark>",
    "</mark>", "`", "*", "_", "~", "[", "]", "(", ")", "![[a.png]]", "https://x.y", "\\", "x", " ", "[[a|b]]", "www.x.y", "a@b.c", "[[", "]]", "![[", "\u{c}", "\u{b}",
    "$", "$$", "$x$", "$x$5", "5", "{", "}", "$$\nx\n$$", "```math\n", "<sub>", "</sub>", "<sup>", "</sup>", "<u>", "</u>", "<br>",
    "<br/>", "<img src=a.png>", "<img src=\"b\"\nwidth=3>",
];

#[derive(Arbitrary, Debug)]
enum Piece {
    Token(u8),
    Raw(String),
}

#[derive(Arbitrary, Debug)]
struct Input {
    doc: Vec<Piece>,
    edits: Vec<(u16, u8, Vec<Piece>)>,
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
    let edits: Vec<(u16, u8, String)> = input.edits.iter().take(16).map(|(at, del, ins)| (*at, *del, text(ins))).collect();
    pile_markdown::fuzz::edits(&doc, &edits);
});
