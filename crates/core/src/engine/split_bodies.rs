//! Correcting what was derived from mail whose text comes in several parts:
//! older versions read only the first (0092).

use super::*;
use std::time::Duration;

use tracing::{debug, warn};

const KEY: &str = "split_bodies";
/// Sorts after every message id.
const DONE: &str = "~done";
/// Messages read per batch, and the pause between batches so the pass stays
/// in the background.
const BATCH: u32 = 200;
const PAUSE: Duration = Duration::from_millis(100);

impl Engine {
    /// Once per database, rereads every stored copy. Picks up where it
    /// stopped on the next start.
    pub(crate) async fn split_bodies_worker(this: std::sync::Weak<Self>) {
        let mut total = 0;
        loop {
            let Some(e) = this.upgrade() else { return };
            let e2 = e.clone();
            match tokio::task::spawn_blocking(move || crate::store::background(|| e2.reread_split_bodies(BATCH))).await {
                Ok(Ok(Some(n))) => total += n,
                Ok(Ok(None)) => {
                    if total > 0 {
                        debug!("split bodies: corrected {total}");
                        e.emit(CoreEvent::DataChanged);
                    }
                    return;
                }
                Ok(Err(err)) => {
                    warn!("split bodies: {err:#}");
                    return;
                }
                Err(_) => return,
            }
            drop(e);
            tokio::time::sleep(PAUSE).await;
        }
    }

    /// Reread the next `n` stored copies, and have the preview, search index
    /// and AI folder redone for those older versions misread, or whose
    /// preview is out of date. Returns how many were, or None once all are
    /// read (and records that).
    pub fn reread_split_bodies(&self, n: u32) -> Result<Option<usize>> {
        let after = self.store.get_setting::<String>(KEY)?.unwrap_or_default();
        if after == DONE {
            return Ok(None);
        }
        let rows = self.store.messages_with_body(&after, n)?;
        let Some((last, ..)) = rows.last() else {
            self.store.set_setting(KEY, &DONE)?;
            return Ok(None);
        };
        let mut fixed = 0;
        for (id, hash, snippet) in &rows {
            // One that's missing or unreadable keeps what it has.
            let Some(p) = self.blobs.get(hash).ok().flatten().as_deref().and_then(satchel_mime::parse) else { continue };
            if p.past_first || (!p.snippet.is_empty() && p.snippet != *snippet) {
                self.store.body_reread(id, Some(p.snippet.as_str()).filter(|s| !s.is_empty()))?;
                fixed += 1;
            }
        }
        self.store.set_setting(KEY, last)?;
        Ok(Some(fixed))
    }
}
