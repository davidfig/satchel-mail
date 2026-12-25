// SPDX-License-Identifier: MIT OR Apache-2.0
//! MIME helpers: parse incoming mail into Satchel's model, sanitize HTML,
//! extract attachments, build outgoing messages, and quote/strip replies.

use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::{DateTime, TimeZone, Utc};
use mail_parser::{MessageParser, MimeHeaders};
use satchel_api::{Address, Attachment, Unsubscribe};
use pictures::{picture_id, shown_pictures};
mod agent_text;
mod auth;
mod bodies;
mod build;
mod css;
mod formatting;
mod forward;
mod html;
mod html_text;
mod original;
mod parse;
mod pictures;
mod rebuild;
mod safety;
mod slim;
mod styles;
#[cfg(test)]
mod tests;
mod text;
mod trackers;

pub use agent_text::{agent_body, agent_source, agent_text, clean_link};
pub use build::*;
pub use formatting::{EditableBody, editable_draft, has_formatting};
pub use forward::{FORWARD_LABEL, is_forward_subject, strip_history};
pub use html::*;
pub use html_text::{html_to_text, visible_text};
pub use original::{lacks_pictures, Quoted, QuotedPicture, forward_block, needs_html, quote_original, reply_block};
pub use parse::*;
pub use rebuild::{Body, Part, Slim, header_block, keeps_contents, rebuild};
pub use auth::{AuthServers, auth_block_failure, auth_block_verified, auth_failure, auth_verified, authserv_id, dkim_aligned};
pub use safety::{base_domain, clean_filename, deceptive_links, email_domain, is_archive, is_hidden_char, is_risky_attachment, parse_mailto, parse_unsubscribe};
pub use slim::{KEEP_INLINE_BYTES, SLIM_FROM_BYTES, strip_attachments};
pub use text::*;
