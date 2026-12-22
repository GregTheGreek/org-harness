//! Owner-only provider sign-in for the desk. The SDK owns the OAuth exchange,
//! the loopback redirect listener and the credential file.
use super::backend::Operation;
use crate::Result;
use nanocode::oai::auth::{ChatGptLogin, chatgpt_auth_status, logout_chatgpt};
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
    /// This desk's chat is configured for the ChatGPT subscription.
    chat_subscription: bool,
    /// That chat is off until the owner signs in.
    chat_waiting: bool,
    chat_error: Option<String>,
}

impl Settings {
    pub(crate) fn new(chat_subscription: bool, chat_waiting: bool) -> Self {
        Self {
            attempt: Arc::new(Atom::new(Attempt::Idle)),
            chat_subscription,
            chat_waiting,
            chat_error: None,
        }
    }

    pub(crate) const fn chat_subscription(&self) -> bool {
        self.chat_subscription
    }

    /// True once after each sign-in, when chat must load the new credential.
    pub(crate) fn take_chat_ready(&mut self) -> bool {
        let ready =
            self.chat_subscription && matches!(self.attempt.read(Clone::clone), Attempt::Done);
        if ready {
            self.attempt.set(Attempt::Idle);
            self.chat_waiting = false;
            self.chat_error = None;
        }
        ready
    }

    pub(crate) fn chat_failed(&mut self, error: String) {
        self.chat_error = Some(error);
    }

    pub(crate) fn authorize(&self, owner: bool, op: &Operation) -> Result<()> {
        if !owner {
            return Err(org_harness::Error::AccessDenied.into());
        }
        if matches!(op, Operation::SettingsSignOut {})
            && matches!(self.attempt.read(Clone::clone), Attempt::Pending(_))
        {
            return Err(
                "Finish the pending sign-in or wait for it to expire before signing out.".into(),
            );
        }
        Ok(())
    }

    pub(crate) async fn handle(&mut self, owner: bool, op: Operation) -> Result<Value> {
        self.authorize(owner, &op)?;
        let file = crate::backend::chatgpt_auth_file()?;
        if matches!(op, Operation::SettingsSignOut {}) {
            logout_chatgpt(&file)?;
            self.attempt.set(Attempt::Idle);
            self.chat_waiting = self.chat_subscription;
            self.chat_error = None;
        }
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
            "credential_file":file,
            "sign_in":sign_in,
            "chat_waiting":self.chat_waiting,
            "chat_error":self.chat_error,
        }))
    }
}
