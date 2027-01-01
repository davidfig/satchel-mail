//! Command dispatch. Every client request lands in [`Engine::handle`].

mod access;

use std::sync::Arc;

use anyhow::Result;
use satchel_api::*;
use serde_json::{Value, json};

use crate::engine::{Caller, Engine, Mode};
use crate::error::{invalid, not_found, to_api};

fn ok<T: serde::Serialize>(v: T) -> Result<Value> {
    Ok(serde_json::to_value(v)?)
}

impl Engine {
    pub async fn handle(self: &Arc<Self>, caller: &Caller, cmd: Command) -> std::result::Result<Value, ApiError> {
        if let Caller::Agent(a) = caller {
            if a.revoked {
                return Err(ApiError::new(ErrorCode::Auth, "agent revoked"));
            }
            // Checked twice on purpose: if `allowed_for_agent` is ever widened by
            // mistake, `agent_may_run` still refuses anything that isn't a read
            // or a proposal.
            if !cmd.allowed_for_agent() || !access::agent_may_run(&cmd) {
                return Err(ApiError::new(ErrorCode::Forbidden, "this action requires the user; agents can only read and propose"));
            }
        }
        self.dispatch(caller, cmd).await.map_err(to_api)
    }

    async fn dispatch(self: &Arc<Self>, caller: &Caller, cmd: Command) -> Result<Value> {
        match cmd {
            Command::Info => {
                let mut info = json!({
                    "version": env!("CARGO_PKG_VERSION"),
                    "mode": if self.mode == Mode::Full { "full" } else { "agent" },
                    "mirror_root": crate::ai_folder::root(&self.settings().mirror),
                    "caller": caller.actor(),
                });
                // Agents use the AI folder; where the database lives is the user's business.
                if matches!(caller, Caller::User) {
                    info["data_dir"] = json!(self.data_dir);
                    info["places_service"] = json!(self.factory.places().map(|p| p.name()));
                }
                ok(info)
            }

            // ---------------------------------------------------------- accounts
            Command::ListAccounts => ok(self.list_accounts(caller)?),
            Command::TestAccount { config, credential } => {
                self.require_user(caller)?;
                self.test_account(&config, &credential).await?;
                ok(json!({ "ok": true }))
            }
            Command::AddAccount { config, credential } => {
                self.require_user(caller)?;
                self.require_full()?;
                ok(self.add_account(config, credential).await?)
            }
            Command::RemoveAccount { account_id } => {
                self.require_user(caller)?;
                self.require_full()?;
                self.remove_account(&account_id)?;
                ok(json!({ "ok": true }))
            }
            Command::UpdateAccount { account_id, config, credential } => {
                self.require_user(caller)?;
                self.require_full()?;
                ok(self.update_account(&account_id, config, credential).await?)
            }
            Command::SetSendAs { account_id, send_as, smtp_credentials } => {
                self.require_user(caller)?;
                self.require_full()?;
                ok(self.set_send_as(&account_id, send_as, smtp_credentials).await?)
            }
            Command::StartOAuth { provider } => {
                self.require_user(caller)?;
                self.require_full()?;
                ok(json!({ "auth_url": self.start_oauth(provider)? }))
            }
            Command::SyncNow { account_id } => {
                self.require_user(caller)?;
                self.sync_now(account_id)?;
                ok(json!({ "ok": true }))
            }

            // ---------------------------------------------------------- mail reads
            Command::ListMailboxes { account_id } => ok(self.list_mailboxes(caller, account_id)?),
            Command::ListSmartFolders => ok(self.list_smart_folders(caller)?),
            Command::SaveSmartFolder { folder } => ok(self.save_smart_folder(caller, folder)?),
            Command::DeleteSmartFolder { id } => ok(self.delete_smart_folder(caller, &id).map(|_| json!({ "ok": true }))?),
            Command::ReorderSmartFolders { ids } => ok(self.reorder_smart_folders(caller, &ids).map(|_| json!({ "ok": true }))?),
            Command::ListThreads { query } => ok(self.list_threads(caller, &query)?),
            Command::CountThreads { query } => {
                let f = self.thread_filter(caller, &query)?;
                ok(json!({ "total": self.store.count_threads(&f)? }))
            }
            Command::GetThread { thread_id } => ok(self.get_thread(caller, thread_id).await?),
            Command::GetMessage { message_id } => {
                self.check_message(caller, &message_id)?;
                ok(self.message_detail(&message_id, false).await?)
            }
            Command::GetRawMessage { message_id } => {
                self.require_user(caller)?;
                let raw = self.full_raw_for(&message_id).await?.ok_or_else(|| not_found("message body"))?;
                ok(json!({ "raw": String::from_utf8_lossy(&raw) }))
            }
            Command::GetAttachment { message_id, attachment_id } => {
                self.check_message(caller, &message_id)?;
                self.get_attachment(caller, &message_id, &attachment_id).await
            }
            Command::LoadRemoteImages { message_id, always_for_sender } => {
                self.require_user(caller)?;
                ok(self.load_remote_images(&message_id, always_for_sender).await?)
            }

            // ---------------------------------------------------------- mail writes
            Command::SetFlags { message_ids, seen, flagged } => {
                self.require_full()?;
                self.set_flags(&message_ids, seen, flagged, &caller.actor())?;
                ok(json!({ "ok": true }))
            }
            Command::CreateMailbox { account_id, name, parent_id } => {
                self.require_user(caller)?;
                self.require_full()?;
                ok(self.create_mailbox(&account_id, &name, parent_id.as_deref(), &caller.actor())?)
            }
            Command::UpdateMailbox { mailbox_id, name, parent_id } => {
                self.require_user(caller)?;
                self.require_full()?;
                ok(self.update_mailbox(&mailbox_id, &name, parent_id.as_deref(), &caller.actor())?)
            }
            Command::DeleteMailbox { mailbox_id } => {
                self.require_user(caller)?;
                self.require_full()?;
                ok(json!({ "moved_to_trash": self.delete_mailbox(&mailbox_id, &caller.actor())? }))
            }
            Command::MarkAllRead { mailbox_id, role, smart_folder_id } => {
                self.require_user(caller)?;
                self.require_full()?;
                let ids = match smart_folder_id {
                    Some(id) => self.mark_smart_folder_read(caller, &id)?,
                    None => self.mark_all_read(mailbox_id.as_deref(), role, &caller.actor())?,
                };
                ok(json!({ "message_ids": ids }))
            }
            Command::EmptyMailbox { mailbox_id, role } => {
                self.require_user(caller)?;
                self.require_full()?;
                ok(json!({ "deleted": self.empty_mailbox(mailbox_id.as_deref(), role, &caller.actor())? }))
            }
            Command::Move { message_ids, mailbox_id } => {
                self.require_full()?;
                let undo = self.placements(&message_ids)?;
                self.move_messages(&message_ids, &mailbox_id, &caller.actor())?;
                ok(json!({ "ok": true, "undo": undo }))
            }
            Command::Archive { message_ids } => {
                self.require_full()?;
                let undo = self.placements(&message_ids)?;
                self.archive(&message_ids, &caller.actor())?;
                ok(json!({ "ok": true, "undo": undo }))
            }
            Command::Trash { message_ids, forever } => {
                self.require_full()?;
                let mut undo = self.placements(&message_ids)?;
                let asked_about = undo.len();
                let deletable = self.trash(&message_ids, forever, &caller.actor())?;
                // Undo is only for what moved: not mail that stayed in Trash,
                // or that was deleted from there for good.
                let mut deleted = 0;
                undo.retain(|p| match self.store.message_ref(&p.message_id) {
                    Ok(Some(r)) => r.mailboxes.len() != p.mailbox_ids.len() || r.mailboxes.iter().any(|(m, _, _)| !p.mailbox_ids.contains(m)),
                    Ok(None) => {
                        deleted += 1;
                        false
                    }
                    Err(_) => true,
                });
                ok(json!({ "ok": true, "undo": undo, "deleted": deleted, "deletable": deletable, "staying": if deletable > 0 { asked_about - deletable } else { 0 } }))
            }
            Command::TrashDrafts { thread_ids } => {
                self.require_user(caller)?;
                self.require_full()?;
                let drafts = self.drafts_in(&thread_ids)?;
                let undo = self.placements_of(&drafts)?;
                self.trash_only(&drafts, false, &caller.actor())?;
                ok(json!({ "ok": true, "undo": undo }))
            }
            Command::TrashDraft { message_id } => {
                self.require_user(caller)?;
                self.require_full()?;
                let draft = self.not_in_trash(message_id)?;
                let undo = self.placements_of(&draft)?;
                self.trash_only(&draft, false, &caller.actor())?;
                ok(json!({ "ok": true, "undo": undo }))
            }
            Command::Restore { placements } => {
                self.require_full()?;
                self.restore(&placements, &caller.actor())?;
                ok(json!({ "ok": true }))
            }
            Command::SetLabels { message_ids, add, remove } => {
                self.require_full()?;
                self.set_labels(&message_ids, &add, &remove, &caller.actor())?;
                ok(json!({ "ok": true }))
            }
            Command::MarkSpam { message_ids } => {
                self.require_user(caller)?;
                self.require_full()?;
                ok(self.mark_spam(&message_ids, &caller.actor())?)
            }
            Command::MarkNotSpam { message_ids } => {
                self.require_user(caller)?;
                self.require_full()?;
                ok(self.mark_not_spam(&message_ids, &caller.actor())?)
            }
            Command::ListSenderRules => {
                self.require_user(caller)?;
                ok(self.store.list_sender_rules()?)
            }
            Command::SetSenderRule { email, verdict } => {
                self.require_user(caller)?;
                self.require_full()?;
                self.set_sender_rule(&email, verdict)?;
                ok(json!({ "ok": true }))
            }
            Command::ListFavoriteSenders => {
                self.require_user(caller)?;
                ok(self.store.list_favorite_senders()?)
            }
            Command::SetFavoriteSenders { emails, favorite } => {
                self.require_user(caller)?;
                self.require_full()?;
                self.set_favorite_senders(&emails, favorite)?;
                ok(json!({ "ok": true }))
            }
            Command::Unsubscribe { message_id } => {
                self.require_user(caller)?;
                self.require_full()?;
                ok(self.unsubscribe(&message_id).await?)
            }
            Command::SaveDraft { draft } => {
                self.require_full()?;
                let (id, version) = self.save_draft(draft, true)?;
                ok(json!({ "draft_id": id, "version": version }))
            }
            Command::DeleteDraft { draft_id } => {
                self.require_full()?;
                self.delete_draft(&draft_id)?;
                ok(json!({ "ok": true }))
            }
            Command::ListDrafts => ok(self.store.list_drafts()?),
            Command::EditDraft { message_id } => {
                self.require_full()?;
                ok(self.edit_draft(&message_id).await?)
            }
            Command::Send { draft, version } => {
                self.require_full()?;
                self.fetch_original(&draft).await?;
                ok(json!({ "op_id": self.send(draft, version, &caller.actor())? }))
            }
            Command::ComposeReply { message_id, mode, include_original } => ok(self.compose_reply(&message_id, mode, include_original).await?),
            Command::GetOriginal { message_id, forward } => ok(self.get_original(&message_id, forward).await?),
            Command::SuggestAddresses { prefix } => {
                self.require_user(caller)?;
                ok(self.suggest_addresses(prefix.trim())?)
            }
            Command::GetPerson { emails } => {
                self.require_user(caller)?;
                ok(self.get_person(&emails)?)
            }

            // ---------------------------------------------------------- calendar
            Command::ListCalendars => {
                self.check_calendar_access(caller)?;
                ok(self.list_calendars(caller)?)
            }
            Command::SetCalendarVisible { calendar_id, visible } => {
                self.require_user(caller)?;
                self.require_full()?;
                self.store.set_calendar_visible(&calendar_id, visible)?;
                self.emit(CoreEvent::CalendarChanged { account_id: String::new() });
                ok(json!({ "ok": true }))
            }
            Command::ListEvents { from, to, calendar_ids } => {
                self.check_calendar_access(caller)?;
                ok(self.list_events(caller, from, to, calendar_ids)?)
            }
            Command::GetEvent { event_id, recurrence_id } => {
                self.check_calendar_access(caller)?;
                let e = self.get_event(caller, &event_id)?;
                match recurrence_id {
                    Some(rid) => ok(crate::calendar::occurrence_event(&self.store, &event_id, rid)?),
                    None => ok(e),
                }
            }
            Command::CreateEvent { event } => {
                self.require_full()?;
                ok(self.create_event(event, &caller.actor())?)
            }
            Command::UpdateEvent { event, occurrence } => {
                self.require_full()?;
                match occurrence {
                    Some(o) => ok(self.update_occurrence(event, o, &caller.actor())?),
                    None => ok(self.update_event(event, &caller.actor())?),
                }
            }
            Command::DeleteEvent { event_id, occurrence } => {
                self.require_full()?;
                match occurrence {
                    Some(o) => self.delete_occurrence(&event_id, o, &caller.actor())?,
                    None => self.delete_event(&event_id, &caller.actor())?,
                }
                ok(json!({ "ok": true }))
            }
            Command::RespondToInvite { event_id, response } => {
                self.require_full()?;
                self.respond(&event_id, response, &caller.actor())?;
                ok(json!({ "ok": true }))
            }
            Command::RespondToEmailInvite { message_id, response } => {
                self.require_user(caller)?;
                self.require_full()?;
                ok(self.respond_email_invite(&message_id, response).await?)
            }
            Command::FindFreeTime { from, to, duration_minutes, day_start_hour, day_end_hour, timezone } => {
                self.check_calendar_access(caller)?;
                ok(self.find_free_time(caller, from, to, duration_minutes, day_start_hour, day_end_hour, timezone.as_deref())?)
            }
            Command::ListAlerts => {
                self.require_user(caller)?;
                ok(self.list_alerts()?)
            }
            Command::ListUpcomingAlerts { until } => {
                self.require_user(caller)?;
                ok(self.upcoming_alerts(chrono::Utc::now(), until)?)
            }
            Command::SnoozeAlert { alert_id, until } => {
                self.require_user(caller)?;
                self.require_full()?;
                self.snooze_alert(&alert_id, until)?;
                ok(json!({ "ok": true }))
            }
            Command::DismissAlert { alert_id } => {
                self.require_user(caller)?;
                self.require_full()?;
                self.dismiss_alert(alert_id.as_deref())?;
                ok(json!({ "ok": true }))
            }
            Command::SuggestLocations { query } => ok(self.suggest_locations(&query).await?),

            // ---------------------------------------------------------- contacts
            Command::ListContacts { search, limit } => ok(self.list_contacts(caller, search.as_deref(), limit)?),
            Command::GetContact { contact_id } => ok(self.get_contact(caller, &contact_id)?),
            Command::ListAddressBooks => ok(self.list_address_books(caller)?),
            Command::SaveContact { contact, address_book_id } => {
                self.require_user(caller)?;
                self.require_full()?;
                ok(self.save_contact(contact, address_book_id.as_deref(), &caller.actor())?)
            }
            Command::DeleteContact { contact_id } => {
                self.require_user(caller)?;
                self.require_full()?;
                self.delete_contact(&contact_id, &caller.actor())?;
                ok(json!({ "ok": true }))
            }
            Command::MergeContacts { contact_ids } => {
                self.require_user(caller)?;
                self.require_full()?;
                ok(self.merge_contacts(&contact_ids, &caller.actor())?)
            }

            // ---------------------------------------------------------- proposals
            Command::ListProposals { status } => ok(self.list_proposals(caller, status)?),
            Command::GetProposal { proposal_id } => ok(self.get_proposal(caller, &proposal_id)?),
            Command::CreateProposal { action, rationale, source_thread_ids } => {
                let Caller::Agent(agent) = caller else {
                    return Err(invalid("proposals come from agents; act directly instead"));
                };
                ok(self.create_proposal(agent, action, rationale, source_thread_ids, None)?)
            }
            Command::ReplaceProposal { proposal_id, action, rationale, source_thread_ids } => {
                let Caller::Agent(agent) = caller else {
                    return Err(invalid("only the agent that made a proposal can replace it; edit it when approving instead"));
                };
                ok(self.replace_proposal(agent, &proposal_id, action, rationale, source_thread_ids)?)
            }
            Command::WithdrawProposal { proposal_id } => {
                let Caller::Agent(agent) = caller else {
                    return Err(invalid("only the agent that made a proposal can withdraw it; reject it instead"));
                };
                self.withdraw_proposal(agent, &proposal_id)?;
                ok(json!({ "ok": true }))
            }
            Command::ApproveProposal { proposal_id, edited } => {
                self.require_user(caller)?;
                self.require_full()?;
                ok(self.approve_proposal(&proposal_id, edited).await?)
            }
            Command::RejectProposal { proposal_id, note } => {
                self.require_user(caller)?;
                self.require_full()?;
                self.reject_proposal(&proposal_id, note)?;
                ok(json!({ "ok": true }))
            }

            // ---------------------------------------------------------- agents
            Command::ListAgents => {
                self.require_user(caller)?;
                ok(self.store.list_agents()?)
            }
            // Agent management and settings change what agents may do, so they
            // need the app's own process: a `satchel call` beside the running
            // app (agent mode) can't widen a policy or mint a token.
            Command::CreateAgent { name, policy } => {
                self.require_user(caller)?;
                self.require_full()?;
                let (agent, token) = self.create_agent(&name, &policy)?;
                ok(json!({ "agent": agent, "token": token }))
            }
            Command::UpdateAgent { agent_id, name, policy } => {
                self.require_user(caller)?;
                self.require_full()?;
                self.store.update_agent(&agent_id, name.as_deref(), policy.as_ref())?;
                ok(self.store.get_agent(&agent_id)?)
            }
            Command::RevokeAgent { agent_id } => {
                self.require_user(caller)?;
                self.require_full()?;
                self.store.revoke_agent(&agent_id)?;
                self.store.audit("user", "agent_revoked", &json!({ "agent": agent_id }))?;
                ok(json!({ "ok": true }))
            }

            Command::NewAgentToken { agent_id } => {
                self.require_user(caller)?;
                self.require_full()?;
                ok(self.new_agent_token(&agent_id)?)
            }

            // ---------------------------------------------------------- sync (0080)
            Command::GetSync => {
                self.require_user(caller)?;
                ok(self.sync_status()?)
            }
            Command::EnableSync { folder } => {
                self.require_user(caller)?;
                self.require_full()?;
                ok(json!({ "code": self.enable_sync(&folder).await? }))
            }
            Command::JoinSync { folder, code } => {
                self.require_user(caller)?;
                self.require_full()?;
                // Joined even if the first pass reports a problem; the status says what.
                if let Err(e) = self.join_sync(&folder, &code).await {
                    if self.sync_config_exists()? {
                        tracing::warn!("sync: {e:#}");
                    } else {
                        return Err(e);
                    }
                }
                ok(self.sync_status()?)
            }
            Command::DisableSync => {
                self.require_user(caller)?;
                self.require_full()?;
                self.disable_sync().await?;
                ok(self.sync_status()?)
            }
            Command::SyncSettingsNow => {
                self.require_user(caller)?;
                self.require_full()?;
                let _ = self.sync_pass().await;
                ok(self.sync_status()?)
            }

            // ---------------------------------------------------------- misc
            Command::GetSettings => ok(self.settings()),
            Command::UpdateSettings { settings } => {
                self.require_user(caller)?;
                self.require_full()?;
                self.save_settings(settings)?;
                ok(self.settings())
            }
            Command::ListAudit { limit } => {
                self.require_user(caller)?;
                ok(self.store.list_audit(limit.unwrap_or(200).min(2000))?)
            }
            Command::ListOutbox => ok(self.store.list_outbox()?),
            Command::RetryOutbox { id } => {
                self.require_user(caller)?;
                self.require_full()?;
                self.retry_op(&id)?;
                ok(json!({ "ok": true }))
            }
        }
    }
}
