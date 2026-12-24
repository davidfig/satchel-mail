//! The message a reply or forward carries below what was typed: quoted as
//! plain text, or as it looks (0094).

use anyhow::Result;
use base64::Engine as _;
use satchel_api::*;
use satchel_mime::{Parsed, Picture};

use crate::engine::Engine;
use crate::error::{err, invalid};
use crate::store::StoredMessage;

/// The parts of a draft as they go into the message.
#[derive(Default)]
pub(crate) struct OutgoingBody {
    pub text: String,
    pub html: Option<String>,
    pub pictures: Vec<Picture>,
    /// (filename, mime type, bytes)
    pub files: Vec<(String, String, Vec<u8>)>,
}

/// The original quoted in plain text, under the line or header block that
/// introduces it.
pub(crate) fn quoted_text(m: &MessageDetail, forward: bool) -> String {
    quote(&introduced(&m.summary, m.text_body.clone(), None), forward)
}

fn quote(p: &Parsed, forward: bool) -> String {
    if forward { satchel_mime::forward_body(p) } else { satchel_mime::quote_for_reply(&p.text, p.from.as_ref(), p.date) }
}

/// A message with what its quote is introduced by, as the store has it.
fn introduced(m: &MessageSummary, text: String, html: Option<String>) -> Parsed {
    Parsed { subject: m.subject.clone(), from: m.from.clone(), to: m.to.clone(), date: Some(m.date), text, html, ..Default::default() }
}

/// The message a draft carries something of: the one it forwards, or the one
/// it answers if that goes below the text.
fn original_of(d: &Draft) -> Option<&Id> {
    d.forward_of.as_ref().or(d.in_reply_to.as_ref().filter(|_| d.include_original))
}

/// Whether `d` may carry `m`: a forward only sends its own account's mail,
/// but a reply can be sent from another of the user's addresses.
fn may_carry(d: &Draft, m: &StoredMessage) -> bool {
    d.forward_of.is_none() || m.summary.account_id == d.account_id
}

/// Whether the stored copy of `m`, `raw`, lacks something `d` carries.
fn lacks_contents(m: &StoredMessage, d: &Draft, raw: &[u8]) -> bool {
    let file = |a: &Attachment| d.forward_of.is_some() && a.forwarded() && !d.leave_out.contains(&a.id);
    m.partial && (m.attachments.iter().any(file) || (d.include_original && satchel_mime::lacks_pictures(raw)))
}

impl Engine {
    pub(crate) async fn get_original(&self, message_id: &str, forward: bool) -> Result<OriginalMessage> {
        let m = self.message_detail(message_id, false).await?;
        if m.body_pending {
            return Err(err(ErrorCode::Network, "the original message isn't downloaded yet; try again when you're online"));
        }
        // Decided from the message itself, as sending does.
        let formatted = self.raw_for(message_id).await?.as_deref().and_then(satchel_mime::parse).and_then(|p| p.html).is_some_and(|h| satchel_mime::needs_html(&h));
        let html = m.html_body.as_deref().filter(|_| formatted).map(|h| {
            let p = introduced(&m.summary, String::new(), None);
            if forward { satchel_mime::forward_block(&p, h) } else { satchel_mime::reply_block(&p, h) }
        });
        Ok(OriginalMessage {
            text: quoted_text(&m, forward),
            remote_images_allowed: m.remote_images_allowed,
            remote_images_blocked: html.is_some() && m.remote_images_blocked,
            html,
            attachments: if forward { m.attachments.into_iter().filter(|a| a.forwarded()).collect() } else { vec![] },
        })
    }

    /// Download what a draft carries of another message, if the stored copy lacks it.
    pub(crate) async fn fetch_original(&self, d: &Draft) -> Result<()> {
        let Some(id) = original_of(d) else { return Ok(()) };
        // The first download may leave the attachments out; the second doesn't.
        for _ in 0..2 {
            let Some(m) = self.store.message_row(id)?.filter(|m| may_carry(d, m)) else { return Ok(()) };
            let stored = m.blob_hash.as_ref().and_then(|h| self.blobs.get(h).ok().flatten());
            if stored.is_some_and(|raw| !lacks_contents(&m, d, &raw)) {
                break;
            }
            self.full_raw_for(id).await.map_err(|e| {
                let what = if d.forward_of.is_some() { "message being forwarded, so its attachments can't be included" } else { "message you're answering, so it can't be quoted" };
                err(ErrorCode::Network, format!("couldn't download the {what}: {e:#}"))
            })?;
        }
        Ok(())
    }

    /// A draft's text, HTML and files, with what it carries of the original.
    /// The server's copy of a draft (`for_draft_folder`) goes on without an
    /// original that can't be read; a message is never sent that way.
    pub(crate) fn outgoing_body(&self, d: &Draft, for_draft_folder: bool) -> Result<OutgoingBody> {
        let mut out = OutgoingBody { text: d.body_text.clone(), html: d.body_html.clone(), ..Default::default() };
        for a in &d.attachments {
            let data = base64::engine::general_purpose::STANDARD.decode(&a.data_base64)?;
            let shown = a.content_id.as_ref().filter(|c| {
                satchel_mime::is_valid_message_id(c) && a.mime_type.starts_with("image/") && d.body_html.as_ref().is_some_and(|h| h.contains(&format!("\"cid:{c}\"")))
            });
            match shown {
                Some(c) => out.pictures.push(Picture { content_id: c.clone(), filename: a.filename.clone(), mime_type: a.mime_type.clone(), data }),
                None => out.files.push((a.filename.clone(), a.mime_type.clone(), data)),
            }
        }
        let mut css = String::new();
        if let Some(id) = original_of(d) {
            match self.original_raw(id, d)? {
                Ok((m, raw)) => css = add_original(&mut out, d, &m, &raw),
                Err(_) if for_draft_folder => {}
                Err(e) => return Err(e),
            }
        }
        out.html = out.html.map(|h| satchel_mime::html_document(&css, &h));
        Ok(out)
    }

    /// The original and its contents, or why it can't go out.
    fn original_raw(&self, id: &str, d: &Draft) -> Result<Result<(StoredMessage, Vec<u8>)>> {
        let forward = d.forward_of.is_some();
        let Some(m) = self.store.message_row(id)? else {
            return Ok(Err(invalid(if forward {
                "the message you're forwarding was deleted, so its attachments can't be sent; copy the text into a new message to send it without them"
            } else {
                "the message you're answering was deleted, so it can't be quoted; remove it from the reply to send it"
            })));
        };
        if !may_carry(d, &m) {
            return Ok(Err(invalid("can't forward a message from another account")));
        }
        let raw = m.blob_hash.as_ref().and_then(|h| self.blobs.get(h).ok().flatten()).filter(|raw| !lacks_contents(&m, d, raw));
        Ok(match raw {
            Some(raw) => Ok((m, raw)),
            None => Err(err(ErrorCode::Network, if forward { "the forwarded message's attachments aren't downloaded yet; open it, then send again" } else { "the message you're answering isn't downloaded yet; open it, then send again" })),
        })
    }
}

/// Puts the original below what was typed, and a forward's files with the
/// rest. Returns the CSS its HTML needs.
fn add_original(out: &mut OutgoingBody, d: &Draft, m: &StoredMessage, raw: &[u8]) -> String {
    let forward = d.forward_of.is_some();
    let mut css = String::new();
    let mut in_place: Vec<String> = vec![];
    if d.include_original {
        let parsed = satchel_mime::parse(raw).unwrap_or_default();
        // Only the version the composer showed goes out: the other may say
        // something else.
        let html = parsed.html.filter(|h| satchel_mime::needs_html(h));
        let formatted = html.is_some();
        let mut p = Parsed { attachments: parsed.attachments, ..introduced(&m.summary, parsed.text, html) };
        // HTML only when something needs it: the text typed, or the original.
        if formatted || out.html.is_some() {
            let q = satchel_mime::quote_original(raw, &p);
            if formatted {
                p.text = satchel_mime::visible_text(&q.html);
            }
            let typed = out.html.take().unwrap_or_else(|| satchel_mime::text_to_html(out.text.trim_end()));
            let below = if forward { satchel_mime::forward_block(&p, &q.html) } else { satchel_mime::reply_block(&p, &q.html) };
            out.html = Some(format!("{typed}{below}"));
            css = q.css;
            in_place = q.pictures.iter().map(|x| x.attachment_id.clone()).collect();
            out.pictures.extend(q.pictures.into_iter().map(|x| x.picture));
        }
        out.text = format!("{}{}", out.text.trim_end(), quote(&p, forward));
    }
    if forward {
        for a in m.attachments.iter().filter(|a| a.forwarded() && !d.leave_out.contains(&a.id)) {
            // Shown in place is enough, unless it's listed as a file as well.
            if a.inline && in_place.contains(&a.id) {
                continue;
            }
            if let Some(file) = satchel_mime::attachment_bytes(raw, &a.id) {
                out.files.push(file);
            }
        }
    }
    css
}
