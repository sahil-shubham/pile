use similar::{TextDiff, ChangeTag};
use unicode_segmentation::UnicodeSegmentation;
fn main() {
    let old = "The cat came back the very next day. We thought he was a goner. He sat by the door.\n\nSecond paragraph stays.\n";
    let new = "He sat by the door. The cat returned the next morning. We thought he was a goner.\n\nSecond paragraph stays.\n";
    let o: Vec<&str> = old.split_sentence_bounds().collect();
    let n: Vec<&str> = new.split_sentence_bounds().collect();
    let d = TextDiff::from_slices(&o, &n);
    for c in d.iter_all_changes() { let t = match c.tag() { ChangeTag::Equal=>"  ", ChangeTag::Delete=>"- ", ChangeTag::Insert=>"+ " }; println!("{t}{:?}", c.value()); }
    // word-level on same input, Patience
    let d2 = TextDiff::configure().algorithm(similar::Algorithm::Patience).diff_unicode_words(old, new);
    let mut s=String::new(); for c in d2.iter_all_changes(){ match c.tag(){ChangeTag::Equal=>s.push_str(c.value()),ChangeTag::Delete=>s.push_str(&format!("[-{}-]",c.value())),ChangeTag::Insert=>s.push_str(&format!("{{+{}+}}",c.value()))}} println!("words/patience: {s}");
}
