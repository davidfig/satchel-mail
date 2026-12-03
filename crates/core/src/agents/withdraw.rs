//! An agent taking back, or replacing, one of its own proposals that is
//! still waiting for the user (0084).
//!
//! A change is a new proposal and the old one withdrawn, never an edit in
//! place: the user approves a proposal by id, so an edit could land between
//! reading it in Review and clicking Approve.

use anyhow::Result;
use satchel_api::*;
use serde_json::json;

use crate::engine::{Caller, Engine};
use crate::error::{err, not_found};

impl Engine {
    /// `agent`'s own proposal `id`, if it's still waiting (pending or stale).
    /// Another agent's proposal is "not found", as for `GetProposal`.
    fn own_waiting_proposal(&self, agent: &Agent, id: &str) -> Result<Proposal> {
        let (p, _) = self.store.get_proposal(id)?.ok_or_else(|| not_found("proposal"))?;
        if p.agent_id != agent.id {
            return Err(not_found("proposal"));
        }
        if !matches!(p.status, ProposalStatus::Pending | ProposalStatus::Stale) {
            return Err(already_decided(&p));
        }
        Ok(p)
    }

    /// A new proposal in place of `id`, which is withdrawn. If the new one
    /// can't be made (it's invalid, or over the rate limit), `id` stays.
    pub(crate) fn replace_proposal(&self, agent: &Agent, id: &str, action: ProposalAction, rationale: String, source_thread_ids: Vec<String>) -> Result<Proposal> {
        let old = self.own_waiting_proposal(agent, id)?;
        let new = self.create_proposal(agent, action, rationale, source_thread_ids, Some(id))?;
        self.withdraw(agent, &old, &format!("Replaced by proposal {}", new.id))?;
        Ok(new)
    }

    pub(crate) fn withdraw_proposal(&self, agent: &Agent, id: &str) -> Result<()> {
        let p = self.own_waiting_proposal(agent, id)?;
        self.withdraw(agent, &p, "Withdrawn by the agent")
    }

    fn withdraw(&self, agent: &Agent, p: &Proposal, note: &str) -> Result<()> {
        if !self.store.withdraw_proposal(&p.id, note)? {
            // The user decided it in the meantime.
            let now = self.store.get_proposal(&p.id)?.map(|x| x.0).unwrap_or_else(|| p.clone());
            return Err(already_decided(&now));
        }
        self.proposal_decided(&p.id, false);
        let actor = Caller::Agent(agent.clone()).actor();
        self.store.audit(&actor, "proposal_withdrawn", &json!({ "proposal": p.id, "summary": p.summary, "note": note }))?;
        self.emit(CoreEvent::ProposalsChanged);
        Ok(())
    }
}

fn already_decided(p: &Proposal) -> anyhow::Error {
    err(ErrorCode::Conflict, format!("proposal is already {}; only one that is still waiting can be changed or withdrawn", crate::store::proposal_status_str(p.status)))
}
