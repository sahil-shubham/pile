use similar::{TextDiff, ChangeTag, InlineChangeOptions, InlineChangeMode};
fn show_similar(label: &str, d: &TextDiff<'_, '_, str>) {
    let mut s = String::new();
    for c in d.iter_all_changes() {
        match c.tag() { ChangeTag::Equal => s.push_str(c.value()),
            ChangeTag::Delete => { s.push_str("[-"); s.push_str(c.value()); s.push_str("-]") }
            ChangeTag::Insert => { s.push_str("{+"); s.push_str(c.value()); s.push_str("+}") } }
    }
    println!("{label}:\n{s}");
}
fn main() {
    let old = "The cat came back the very next day. We thought he was a goner.\n\nSecond paragraph stays.\n";
    let new = "The cat returned the next morning. We thought he was gone for good.\n\nSecond paragraph stays.\n";
    show_similar("similar from_words", &TextDiff::from_words(old, new));
    show_similar("similar from_unicode_words", &TextDiff::from_unicode_words(old, new));
    show_similar("similar from_chars", &TextDiff::from_chars(old, new));
    let lines = TextDiff::from_lines(old, new);
    for (sem, label) in [(false, "inline default"), (true, "inline semantic_cleanup")] {
        let mut o = InlineChangeOptions::new(); o.mode(InlineChangeMode::UnicodeWords).semantic_cleanup(sem);
        let mut s = String::new();
        for op in lines.ops() { for ch in lines.iter_inline_changes_with_options(op, o) {
            for (emph, v) in ch.iter_strings_lossy() {
                let tag = ch.tag();
                if emph { match tag { ChangeTag::Delete => s.push_str(&format!("[-{v}-]")), ChangeTag::Insert => s.push_str(&format!("{{+{v}+}}")), _ => s.push_str(&v) } }
                else { match tag { ChangeTag::Delete => s.push_str(&format!("<old:{v}>")), ChangeTag::Insert => s.push_str(&format!("<new:{v}>")), _ => s.push_str(&v) } }
            }
        }}
        println!("similar {label}:\n{s}");
    }
    let mut s = String::new();
    for c in dissimilar::diff(old, new) { match c { dissimilar::Chunk::Equal(t)=>s.push_str(t), dissimilar::Chunk::Delete(t)=>s.push_str(&format!("[-{t}-]")), dissimilar::Chunk::Insert(t)=>s.push_str(&format!("{{+{t}+}}")) } }
    println!("dissimilar:\n{s}");
}
