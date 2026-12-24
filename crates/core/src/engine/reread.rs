//! Correcting what older versions derived from mail they misread: text in
//! several parts, of which they read only the first (0092), and pictures
//! marked inline that the message never shows (0093).

use super::*;
use std::time::Duration;

use tracing::{debug, warn};

const KEY: &str = "split_bodies";
const PICTURES_KEY: &str = "inline_pictures";
/// Sorts after every message id.
const DONE: &str = "~done";
/// Messages read per batch, and the pause between batches so the pass stays
/// in the background.
const BATCH: u32 = 200;
const PAUSE: Duration = Duration::from_millis(100);

impl Engine {
    /// Both passes, each once per database. They pick up where they stopped
    /// on the next start.
    pub(crate) async fn reread_worker(this: std::sync::Weak<Self>) {
        Self::reread_pass(&this, "split bodies", Self::reread_split_bodies).await;
        Self::reread_pass(&this, "inline pictures", Self::reread_inline_pictures).await;
    }

    async fn reread_pass(this: &std::sync::Weak<Self>, name: &str, step: fn(&Self, u32) -> Result<Option<usize>>) {
        let mut total = 0;
        loop {
            let Some(e) = this.upgrade() else { return };
            let e2 = e.clone();
            match tokio::task::spawn_blocking(move || crate::store::background(|| step(&e2, BATCH))).await {
                Ok(Ok(Some(n))) => total += n,
                Ok(Ok(None)) => {
                    if total > 0 {
                        debug!("{name}: corrected {total}");
                        e.emit(CoreEvent::DataChanged);
                    }
                    return;
                }
                Ok(Err(err)) => {
                    warn!("{name}: {err:#}");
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

    /// Reread the next `n` stored copies with an inline part, and list the
    /// pictures the message doesn't show. Returns like `reread_split_bodies`.
    pub fn reread_inline_pictures(&self, n: u32) -> Result<Option<usize>> {
        let after = self.store.get_setting::<String>(PICTURES_KEY)?.unwrap_or_default();
        if after == DONE {
            return Ok(None);
        }
        let rows = self.store.messages_with_inline(&after, n)?;
        let Some((last, ..)) = rows.last() else {
            self.store.set_setting(PICTURES_KEY, &DONE)?;
            return Ok(None);
        };
        let mut fixed = 0;
        for (id, hash, stored) in &rows {
            let Some(p) = self.blobs.get(hash).ok().flatten().as_deref().and_then(satchel_mime::parse) else { continue };
            // Only the flag: a copy without attachment contents has no sizes.
            let mut atts = stored.clone();
            for a in &mut atts {
                if let Some(now) = p.attachments.iter().find(|n| n.id == a.id) {
                    a.inline = now.inline;
                }
            }
            if atts.iter().zip(stored).any(|(a, b)| a.inline != b.inline) {
                self.store.set_attachments(id, &atts)?;
                fixed += 1;
            }
        }
        self.store.set_setting(PICTURES_KEY, last)?;
        Ok(Some(fixed))
    }
}
