//! The journal's cases from `docs/PLAN-sync.md` ("What you see"), written out, each checked against
//! the oracle and the properties as well as its expected text.

mod common;

use common::{Oracle, check_history};
use pile_merge::reference::Reference;
use pile_merge::{Doc, Edit, EditId, Op, Writer};

/// A history built edit by edit; each writer's edits follow its own previous one.
struct Story {
    doc: Reference,
    seqs: Vec<(String, u32)>,
}

impl Story {
    fn new() -> Self {
        Story {
            doc: Reference::new(),
            seqs: Vec::new(),
        }
    }

    /// `writer` makes `op` at `time`, having seen `seen` (edit ids as "writer#seq").
    fn edit(&mut self, writer: &str, seen: &[&str], time: u64, op: Op) -> String {
        let seq = match self.seqs.iter_mut().find(|(w, _)| w == writer) {
            Some((_, s)) => {
                *s += 1;
                *s
            }
            None => {
                self.seqs.push((writer.into(), 0));
                0
            }
        };
        let edit = Edit {
            id: EditId::new(&Writer::new(writer), seq),
            parents: seen.iter().map(|s| id(s)).collect(),
            time,
            op,
        };
        self.doc.add(edit).expect("a valid edit");
        format!("{writer}#{seq}")
    }

    fn text(&self) -> String {
        check_history(&self.doc);
        let merged = self.doc.text();
        let mut engine = Doc::new();
        engine
            .merge(self.doc.edits())
            .expect("the engine takes the same edits");
        assert_eq!(engine.text(), merged, "the engine agrees");
        assert_eq!(
            Oracle::build(&self.doc).text_at(&self.doc.heads()),
            merged,
            "the oracle agrees"
        );
        merged
    }
}

fn id(s: &str) -> EditId {
    let (w, seq) = s.split_once('#').unwrap();
    EditId::new(&Writer::new(w), seq.parse().unwrap())
}

fn ins(at: usize, text: &str) -> Op {
    Op::Insert {
        at,
        text: text.into(),
    }
}

fn del(at: usize, text: &str) -> Op {
    Op::Delete {
        at,
        text: text.into(),
    }
}

#[test]
fn passages_appended_on_two_devices_both_stay_in_the_order_written() {
    let mut s = Story::new();
    let base = s.edit("mac", &[], 100, ins(0, "# Saturday\n\n"));
    // Offline on both: the phone wrote at 9:00, the Mac at 9:30.
    let phone = s.edit("phone", &[&base], 900, ins(12, "Run by the river.\n"));
    s.edit("phone", &[&phone], 905, ins(30, "Cold.\n"));
    s.edit("mac", &[&base], 930, ins(12, "Call about the lease.\n"));
    assert_eq!(
        s.text(),
        "# Saturday\n\nRun by the river.\nCold.\nCall about the lease.\n"
    );
}

#[test]
fn different_paragraphs_changed_on_each_side_are_both_kept() {
    let mut s = Story::new();
    let base = s.edit("mac", &[], 1, ins(0, "one\n\ntwo\n"));
    s.edit("mac", &[&base], 2, ins(3, " more"));
    s.edit("phone", &[&base], 3, ins(8, " too"));
    assert_eq!(s.text(), "one more\n\ntwo too\n");
}

#[test]
fn the_same_words_changed_on_both_sides_keep_both_changes() {
    let mut s = Story::new();
    let base = s.edit("mac", &[], 1, ins(0, "buy milk"));
    s.edit("mac", &[&base], 10, ins(4, "oat "));
    let gone = s.edit("phone", &[&base], 20, del(4, "milk"));
    s.edit("phone", &[&gone], 21, ins(4, "bread"));
    // Nothing either side typed is lost; review marks are the app's job.
    assert_eq!(s.text(), "buy oat bread");
}

#[test]
fn typing_inside_a_paragraph_someone_else_deleted_survives() {
    let mut s = Story::new();
    let base = s.edit("mac", &[], 1, ins(0, "keep\nold paragraph\nkeep"));
    s.edit("phone", &[&base], 2, del(5, "old paragraph\n"));
    s.edit("mac", &[&base], 3, ins(9, "new "));
    assert_eq!(s.text(), "keep\nnew keep");
}

#[test]
fn overlapping_deletes_delete_once() {
    let mut s = Story::new();
    let base = s.edit("mac", &[], 1, ins(0, "abcdef"));
    s.edit("mac", &[&base], 2, del(1, "bcd"));
    s.edit("phone", &[&base], 3, del(2, "cde"));
    assert_eq!(s.text(), "af");
}

#[test]
fn a_paste_and_typing_at_the_same_spot_stay_whole() {
    let mut s = Story::new();
    let base = s.edit("mac", &[], 1, ins(0, "[]"));
    let pasted = "a long pasted paragraph with é and 日本 and 🙂 in it\n".repeat(20);
    s.edit("phone", &[&base], 5, ins(1, &pasted));
    let mut last = base;
    for (i, ch) in "typed".chars().enumerate() {
        last = s.edit("mac", &[&last], 2 + i as u64, ins(1 + i, &ch.to_string()));
    }
    assert_eq!(s.text(), format!("[typed{pasted}]"));
}

#[test]
fn multibyte_text_merges_on_character_boundaries() {
    let mut s = Story::new();
    let base = s.edit("mac", &[], 1, ins(0, "日本🙂"));
    s.edit("mac", &[&base], 2, del(3, "本"));
    s.edit("phone", &[&base], 3, ins(6, "é"));
    s.edit("tablet", &[&base], 1, ins(6, "🙂"));
    assert_eq!(s.text(), "日🙂é🙂");
}

#[test]
fn an_edit_received_twice_changes_nothing() {
    let mut s = Story::new();
    s.edit("mac", &[], 1, ins(0, "x"));
    let again = s.doc.edits()[0].clone();
    assert_eq!(s.doc.add(again), Ok(false));
    assert_eq!(s.text(), "x");
}
