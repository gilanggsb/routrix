//! The pause for a privacy change. The proposal writes nothing. Only the answer to its
//! signed token does, with exactly the patch the token carries.

use serde_json::{Value, json};

use crate::{
    db::Database,
    features::{
        privacy::chat_update::{UPDATE_TOOL, apply, propose},
        usage::chat_approval::PrivacyGrant,
    },
};

use super::{ApprovalAnswer, DashboardChat, Turn};

const ONE_CHANGE: &str =
    "only one privacy change is handled at a time; ask again with all changes in one call";
const NO_UPDATES: &str = "privacy changes are unavailable";

impl Turn {
    /// The approval frame for the first `privacy_update` of the round, if it is valid.
    pub(super) async fn privacy_proposal(
        &self,
        chat: &DashboardChat,
        calls: &[Value],
    ) -> Option<Value> {
        let signer = self.privacy_signer.as_ref()?;
        let call = calls
            .iter()
            .find(|call| call["function"]["name"] == UPDATE_TOOL)?;
        let args = call["function"]["arguments"].as_str().unwrap_or("{}");
        let proposal = propose(&chat.db, args).await.ok()?;
        let now = chat.state.clock.now();
        let token = signer.issue_privacy(&proposal.patch, &proposal.base_hash, now)?;
        let weakens = proposal.changes.iter().any(|change| change.weakens);
        Some(
            json!({"type": "approval", "kind": "privacy", "token": token,
            "changes": proposal.changes, "weakens": weakens}),
        )
    }

    /// Why a `privacy_update` that did not pause the turn was not proposed. A valid one
    /// gets here only when it was not the first of its round.
    pub(super) async fn update_refusal(&self, db: &Database, args: &str) -> String {
        if self.privacy_signer.is_none() {
            return json!({ "error": NO_UPDATES }).to_string();
        }
        let why = match propose(db, args).await {
            Err(error) => error.to_string(),
            Ok(_) => ONE_CHANGE.to_owned(),
        };
        json!({ "error": why }).to_string()
    }

    /// Checks the answer, saves an allowed change, and adds the call with its result to
    /// the conversation. `None` rejects the answer.
    pub(super) async fn resume_privacy(
        &mut self,
        chat: &DashboardChat,
        answer: &ApprovalAnswer,
    ) -> Option<()> {
        let now = chat.state.clock.now();
        let used = &chat.state.used_approvals;
        let grant = self
            .privacy_signer
            .as_ref()?
            .redeem_privacy(&answer.token, now, used)?;
        let (mut patch, mut result) = match grant {
            PrivacyGrant::Expired { patch } => {
                let result = json!({"status": "expired",
                    "message": "The approval expired. Nothing was saved."});
                (patch, result)
            }
            PrivacyGrant::Live { patch, base_hash } if answer.allow => {
                let result = save(chat, &base_hash, &patch).await;
                (patch, result)
            }
            PrivacyGrant::Live { patch, .. } => {
                let result = json!({"status": "denied",
                    "message": "The user denied the change. Nothing was saved."});
                (patch, result)
            }
        };
        drop_samples(&mut patch);
        drop_samples(&mut result);
        self.push_resumed(UPDATE_TOOL, patch.to_string(), result.to_string());
        Some(())
    }
}

/// Sample texts stay in the token and the approval frame only. Sent on to the model, a new
/// rule would match them and could block the reply to its own approval.
fn drop_samples(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove("samples");
            map.values_mut().for_each(drop_samples);
        }
        Value::Array(items) => items.iter_mut().for_each(drop_samples),
        _ => {}
    }
}

/// Saves the patch if the settings are still the ones it was made for.
async fn save(chat: &DashboardChat, base_hash: &str, patch: &Value) -> Value {
    let outcome = chat
        .db
        .replace_privacy_firewall(|current| apply(current, base_hash, patch))
        .await;
    match outcome {
        Ok(Ok(changes)) => {
            chat.state.invalidate_privacy_policy();
            json!({"status": "applied", "changes": changes})
        }
        Ok(Err(refused)) => json!({"status": "not_saved", "message": refused.to_string()}),
        Err(_) => json!({"status": "not_saved", "message": "the settings could not be saved"}),
    }
}
