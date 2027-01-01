//! Undoing a move: remember where messages were filed, and put them back.

use std::collections::{BTreeMap, HashSet};

use anyhow::Result;
use satchel_api::{ErrorCode, Placement};

use crate::engine::Engine;
use crate::error::err;

impl Engine {
    /// Where the messages and their copies are filed now, for undo.
    pub(crate) fn placements(&self, ids: &[String]) -> Result<Vec<Placement>> {
        self.placements_of(&self.with_copies(ids)?)
    }

    /// Where just these messages are filed now, for undo.
    pub(crate) fn placements_of(&self, ids: &[String]) -> Result<Vec<Placement>> {
        let mut out = vec![];
        for id in ids {
            if let Some(r) = self.store.message_ref(id)? {
                out.push(Placement { message_id: r.id, mailbox_ids: r.mailboxes.into_iter().map(|(m, _, _)| m).collect() });
            }
        }
        Ok(out)
    }

    /// Put each message back in exactly the mailboxes it was in. Messages
    /// already there are left alone. If some aren't here any more, the rest
    /// go back and it's an error, rather than saying they all did.
    pub(crate) fn restore(&self, placements: &[Placement], actor: &str) -> Result<()> {
        // Folder accounts: one move per target folder. Label accounts: one
        // label change per (add, remove) pair.
        let mut moves: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut labels: BTreeMap<(String, Vec<String>, Vec<String>), Vec<String>> = BTreeMap::new();
        let mut missing = 0;
        for p in placements {
            let Some(r) = self.store.message_ref(&p.message_id)? else {
                missing += 1;
                continue;
            };
            let Some(first) = p.mailbox_ids.first() else { continue };
            let now: HashSet<&String> = r.mailboxes.iter().map(|(m, _, _)| m).collect();
            let want: HashSet<&String> = p.mailbox_ids.iter().collect();
            if now == want {
                continue;
            }
            if self.uses_labels(&r.account_id) {
                let mut add: Vec<String> = want.difference(&now).map(|m| m.to_string()).collect();
                let mut remove: Vec<String> = now.difference(&want).map(|m| m.to_string()).collect();
                add.sort();
                remove.sort();
                labels.entry((r.account_id, add, remove)).or_default().push(r.id);
            } else if !now.contains(first) {
                moves.entry(first.clone()).or_default().push(r.id);
            }
        }
        for (mailbox, ids) in moves {
            self.move_messages(&ids, &mailbox, actor)?;
        }
        for ((account, add, remove), ids) in labels {
            let refs = ids.iter().filter_map(|id| self.store.message_ref(id).ok().flatten()).collect();
            self.labels_inner(&account, refs, &add, &remove, actor)?;
        }
        if missing > 0 {
            let what = if missing == placements.len() { "Couldn't undo" } else { "Some of this mail couldn't be put back" };
            return Err(err(ErrorCode::NotFound, format!("{what}: Satchel no longer has it where it was. Look in Trash, or the folder it was moved to.")));
        }
        Ok(())
    }
}
