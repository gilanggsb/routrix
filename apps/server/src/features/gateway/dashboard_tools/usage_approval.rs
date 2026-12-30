//! The pause for a stored error body: ask the user, then answer the paused call.

use serde_json::{Value, json};

use crate::{
    db::Database,
    features::{
        gateway::executor_io::remask_preview,
        usage::{
            chat_approval::ApprovalToken,
            chat_tool::{ERROR_DETAIL_TOOL, ErrorDetail, find_error_detail, request_ref_arg},
        },
    },
};

use super::{ApprovalAnswer, DashboardChat, Turn};

impl Turn {
    /// An error detail call that did not pause the turn: answered before, or unknown.
    pub(super) fn error_detail_result(&self, args: &str) -> (String, &'static str) {
        match &self.answered {
            Some((answered, content)) if request_ref_arg(args).as_ref() == Some(answered) => {
                (content.clone(), "done")
            }
            _ => {
                let error = "no stored error body for this requestRef";
                (json!({ "error": error }).to_string(), "error")
            }
        }
    }

    /// The approval frame, when this round asks for an error body that the user has not
    /// answered for. The turn then ends here.
    pub(super) async fn error_approval(
        &self,
        chat: &DashboardChat,
        calls: &[Value],
    ) -> Option<Value> {
        let signer = self.signer.as_ref()?;
        let answered = self.answered.as_ref().map(|(request_ref, _)| request_ref);
        for call in calls {
            if call["function"]["name"] != ERROR_DETAIL_TOOL {
                continue;
            }
            let args = call["function"]["arguments"].as_str().unwrap_or("{}");
            let Some(request_ref) = request_ref_arg(args).filter(|r| Some(r) != answered) else {
                continue;
            };
            let Ok(Some(detail)) = find_error_detail(&chat.db, &self.aliases, &request_ref).await
            else {
                continue;
            };
            let token = signer.issue(&request_ref, &detail.id, chat.state.clock.now())?;
            return Some(
                json!({"type": "approval", "requestRef": request_ref, "token": token,
                "provider": detail.provider, "status": detail.status}),
            );
        }
        None
    }

    /// Checks the answer and adds the paused call with its result to the conversation.
    /// `None` rejects the answer.
    pub(super) async fn resume_error(
        &mut self,
        chat: &DashboardChat,
        answer: &ApprovalAnswer,
    ) -> Option<()> {
        let token = ApprovalToken::parse(&answer.token)?;
        let request_ref = token.request_ref.to_owned();
        let db: &Database = &chat.db;
        let detail = find_error_detail(db, &self.aliases, &request_ref)
            .await
            .ok()??;
        let used = &chat.state.used_approvals;
        let now = chat.state.clock.now();
        if !self.signer.as_ref()?.redeem(&token, &detail.id, now, used) {
            return None;
        }
        let content = if answer.allow {
            error_body_result(chat, &request_ref, detail).await
        } else {
            json!({"requestRef": request_ref, "denied": true,
                "message": "The user denied access to the error body."})
        }
        .to_string();
        let arguments = json!({ "requestRef": request_ref }).to_string();
        self.push_resumed(ERROR_DETAIL_TOOL, arguments, content.clone());
        self.answered = Some((request_ref, content));
        Some(())
    }
}

/// The stored preview, masked again. Without the privacy rules nothing is shown.
async fn error_body_result(chat: &DashboardChat, request_ref: &str, detail: ErrorDetail) -> Value {
    let (Ok(privacy), Ok(known)) = (
        chat.state.privacy_active().await,
        chat.state.known_credentials().await,
    ) else {
        return json!({"error": "the error body is unavailable"});
    };
    let mut body = detail.body;
    remask_preview(&mut body, &privacy.rules, &known);
    json!({"requestRef": request_ref, "provider": detail.provider,
        "status": detail.status, "errorBody": body})
}
