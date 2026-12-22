//! Owner-only provider sign-in for the desk. The SDK owns the OAuth exchange,
//! the loopback redirect listener and the credential file.
use super::backend::Operation;
use crate::Result;
use nanocode::oai::auth::{ChatGptLogin, chatgpt_auth_status};
use nanocode_sync::Atom;
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Clone)]
enum Attempt {
    Idle,
    Pending(String),
    Failed(String),
    Done,
}

pub(crate) struct Settings {
    attempt: Arc<Atom<Attempt>>,
    /// Chat was authorized at start but its ChatGPT credential did not exist.
    chat_waiting: bool,
    chat_error: Option<String>,
}

impl Settings {
    pub(crate) fn new(chat_waiting: bool) -> Self {
        Self {
            attempt: Arc::new(Atom::new(Attempt::Idle)),
            chat_waiting,
            chat_error: None,
        }
    }

    /// True once, after a sign-in that the configured chat was waiting for.
    pub(crate) fn take_chat_ready(&mut self) -> bool {
        let ready = self.chat_waiting && matches!(self.attempt.read(Clone::clone), Attempt::Done);
        self.chat_waiting &= !ready;
        ready
    }

    pub(crate) fn chat_failed(&mut self, error: String) {
        self.chat_error = Some(error);
    }

    pub(crate) async fn handle(&mut self, owner: bool, op: Operation) -> Result<Value> {
        if !owner {
            return Err(org_harness::Error::AccessDenied.into());
        }
        let file = crate::backend::chatgpt_auth_file()?;
        if matches!(op, Operation::SettingsSignIn {})
            && !matches!(self.attempt.read(Clone::clone), Attempt::Pending(_))
        {
            let login = ChatGptLogin::start(file.clone()).await?;
            self.attempt
                .set(Attempt::Pending(login.authorization_url().to_owned()));
            let attempt = self.attempt.clone();
            nanocode_executor::spawn(async move {
                attempt.set(match login.complete().await {
                    Ok(_) => Attempt::Done,
                    Err(error) => Attempt::Failed(error.to_string()),
                });
            });
        }
        let sign_in = match self.attempt.read(Clone::clone) {
            Attempt::Idle => json!({"state":"idle"}),
            Attempt::Pending(url) => json!({"state":"pending","authorization_url":url}),
            Attempt::Failed(error) => json!({"state":"failed","error":error}),
            Attempt::Done => json!({"state":"done"}),
        };
        let chatgpt = match chatgpt_auth_status(&file) {
            Ok(status) => json!({"signed_in":true,"plan":status.plan,"email":status.email}),
            Err(_) => json!({"signed_in":false}),
        };
        Ok(json!({
            "backend":crate::backend::selected().ok(),
            "subscription_selected":crate::backend::chatgpt_selected(),
            "chatgpt":chatgpt,
            "sign_in":sign_in,
            "chat_waiting":self.chat_waiting,
            "chat_error":self.chat_error,
        }))
    }
}
