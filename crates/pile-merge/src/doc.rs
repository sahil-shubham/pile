//! A document as one writer holds it: its text and every edit it has taken.

use crate::oplog::Oplog;
use crate::walk;
use crate::{Edit, EditId, Op, Rejected, Writer};

/// The text at the version of every edit it has, and those edits.
#[derive(Clone, Debug, Default)]
pub struct Doc {
    text: String,
    log: Oplog,
}

impl Doc {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// The edits no other edit came after: the version the text is at, as parents spell it.
    pub fn heads(&self) -> Vec<EditId> {
        self.log.head_ids()
    }

    /// Every edit, in the order they arrived here (each after its parents): what to send to
    /// another writer.
    pub fn edits(&self) -> impl Iterator<Item = &Edit> {
        self.log.entries.iter().map(|e| &e.edit)
    }

    pub fn contains(&self, id: &EditId) -> bool {
        self.log.lv(id).is_some()
    }

    /// An edit `writer` makes to the text as it is now: checked, recorded and applied.
    pub fn edit(&mut self, writer: &Writer, time: u64, op: Op) -> Result<Edit, Rejected> {
        let edit = Edit {
            id: EditId::new(writer, self.log.next_seq(writer)),
            parents: self.heads(),
            time,
            op,
        };
        self.merge(std::slice::from_ref(&edit))?;
        Ok(edit)
    }

    /// Edits from elsewhere, each after its parents (here or earlier in `edits`). Taken all or
    /// none: on success, the ops that turned the old text into the new one, in order (what the
    /// editor applies as changes from elsewhere); on failure, nothing changed. Edits already
    /// here are skipped.
    pub fn merge(&mut self, edits: &[Edit]) -> Result<Vec<Op>, Rejected> {
        let mark = self.log.mark();
        let first = mark.len;
        let mut frontier = self.log.heads.clone();
        frontier.sort_unstable();
        for edit in edits {
            match self.log.check(edit) {
                Ok(Some(parents)) => {
                    self.log.push(edit.clone(), parents);
                }
                Ok(None) => {}
                Err(why) => {
                    self.log.rollback(mark);
                    return Err(why);
                }
            }
        }
        if self.log.len() == first {
            return Ok(Vec::new());
        }
        // Each typed on everything before it (typing here, or catching up with no concurrency):
        // applied as they are.
        let linear = (first..self.log.len()).all(|lv| {
            let follows = self.log.entries[lv].parents == frontier;
            frontier = vec![lv];
            follows
        });
        if linear {
            let mut text = self.text.clone();
            let mut ops = Vec::with_capacity(self.log.len() - first);
            for lv in first..self.log.len() {
                let edit = &self.log.entries[lv].edit;
                if let Err(why) = walk::check_against(&text, &edit.op, &edit.id) {
                    self.log.rollback(mark);
                    return Err(why);
                }
                edit.op.apply(&mut text);
                ops.push(edit.op.clone());
            }
            let mut len = self.text.len();
            for (lv, op) in (first..self.log.len()).zip(&ops) {
                len = match op {
                    Op::Insert { text, .. } => len + text.len(),
                    Op::Delete { text, .. } => len - text.len(),
                };
                self.log.entries[lv].len_after = Some(len);
            }
            self.text = text;
            return Ok(ops);
        }
        match walk::merge(&self.log, first, &self.text) {
            Ok(merged) => {
                for (lv, len) in merged.lens {
                    self.log.entries[lv].len_after = Some(len);
                }
                self.text = merged.text;
                Ok(merged.ops)
            }
            Err(why) => {
                self.log.rollback(mark);
                Err(why)
            }
        }
    }

    /// The text at the version made of `version` and everything before it.
    pub fn text_at(&self, version: &[EditId]) -> Result<String, Rejected> {
        let mut lvs = Vec::with_capacity(version.len());
        for id in version {
            lvs.push(
                self.log
                    .lv(id)
                    .ok_or_else(|| Rejected::UnknownParent(id.clone()))?,
            );
        }
        let edits: Vec<Edit> = self
            .log
            .closure(&lvs)
            .into_iter()
            .map(|lv| self.log.entries[lv].edit.clone())
            .collect();
        let mut doc = Doc::new();
        doc.merge(&edits)?;
        Ok(doc.text)
    }
}
