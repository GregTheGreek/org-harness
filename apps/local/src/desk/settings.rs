//! Owner-only provider sign-in for the desk. The SDK owns the OAuth exchange,
//! the loopback redirect listener and the credential file.
use super::backend::Operation;
use crate::Result;
use crate::backend::Subscription;
use nanocode::claude::{ClaudeHomeLogin, subscription::ClaudeSubscription};
use nanocode::oai::auth::{ChatGptAuthError, ChatGptLogin, chatgpt_auth_status, logout_chatgpt};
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
    /// This desk's chat is configured for a provider subscription.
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
        let provider = crate::backend::settings_subscription();
        if matches!(op, Operation::SettingsSignOut {}) {
            match provider {
                Subscription::ChatGpt => {
                    let file = crate::backend::chatgpt_auth_file()?;
                    nanocode_executor::spawn_blocking(move || logout_chatgpt(&file)).await??;
                }
                Subscription::Claude => ClaudeSubscription::home()?.logout().await?,
            }
            self.attempt.set(Attempt::Idle);
            self.chat_waiting = self.chat_subscription;
            self.chat_error = None;
        }
        if matches!(op, Operation::SettingsSignIn {})
            && !matches!(self.attempt.read(Clone::clone), Attempt::Pending(_))
        {
            let attempt = self.attempt.clone();
            match provider {
                Subscription::ChatGpt => {
                    let login = ChatGptLogin::start(crate::backend::chatgpt_auth_file()?).await?;
                    attempt.set(Attempt::Pending(login.authorization_url().to_owned()));
                    nanocode_executor::spawn(async move {
                        attempt.set(match login.complete().await {
                            Ok(_) => Attempt::Done,
                            Err(error) => Attempt::Failed(error.to_string()),
                        });
                    });
                }
                Subscription::Claude => {
                    let login = ClaudeHomeLogin::start().await?;
                    attempt.set(Attempt::Pending(login.authorization_url().to_owned()));
                    nanocode_executor::spawn(async move {
                        attempt.set(match login.complete().await {
                            Ok(_) => Attempt::Done,
                            Err(error) => Attempt::Failed(error.to_string()),
                        });
                    });
                }
            }
        }
        let sign_in = match self.attempt.read(Clone::clone) {
            Attempt::Idle => json!({"state":"idle"}),
            Attempt::Pending(url) => json!({"state":"pending","authorization_url":url}),
            Attempt::Failed(error) => json!({"state":"failed","error":error}),
            Attempt::Done => json!({"state":"done"}),
        };
        let (name, account, file) = match provider {
            Subscription::ChatGpt => {
                let file = crate::backend::chatgpt_auth_file()?;
                let path = file.clone();
                let account =
                    match nanocode_executor::spawn_blocking(move || chatgpt_auth_status(&path))
                        .await?
                    {
                        Ok(status) => {
                            json!({"state":"signed_in","signed_in":true,"plan":status.plan,"email":status.email})
                        }
                        Err(ChatGptAuthError::Storage { source, .. })
                            if source.kind() == std::io::ErrorKind::NotFound =>
                        {
                            json!({"state":"missing","signed_in":false})
                        }
                        Err(error) => {
                            let (code, message) = match error {
                                ChatGptAuthError::InvalidStore { .. }
                                | ChatGptAuthError::InvalidToken(_) => (
                                    "invalid_credential",
                                    "Stored ChatGPT credentials are malformed. Inspect the credential file before explicitly signing in again.",
                                ),
                                ChatGptAuthError::Storage { .. } => (
                                    "credential_unreadable",
                                    "Stored ChatGPT credentials could not be read. Check the credential file and its permissions, then refresh Settings.",
                                ),
                                _ => (
                                    "credential_status_unavailable",
                                    "ChatGPT credential status is unavailable. Refresh Settings or inspect the credential file before recovery.",
                                ),
                            };
                            json!({"state":"unavailable","signed_in":null,"error":{"code":code,"message":message}})
                        }
                    };
                ("chatgpt", account, file)
            }
            Subscription::Claude => (
                "claude",
                json!({"signed_in":crate::backend::signed_in_async(Subscription::Claude).await?}),
                claude_auth_file()?,
            ),
        };
        Ok(json!({
            "backend":crate::backend::selected().ok(),
            "provider":name,
            "subscription_selected":crate::backend::subscription() == Some(provider),
            "account":account,
            "credential_file":file,
            "warning":(provider == Subscription::Claude).then_some(crate::backend::CLAUDE_SUBSCRIPTION_WARNING),
            "sign_in":sign_in,
            "chat_waiting":self.chat_waiting,
            "chat_error":self.chat_error,
        }))
    }
}

/// nanocode's Claude credential file, as the SDK resolves it.
fn claude_auth_file() -> Result<std::path::PathBuf> {
    let home = match std::env::var_os("NANOCODE_HOME").filter(|path| !path.is_empty()) {
        Some(path) => std::path::PathBuf::from(path),
        None => std::path::PathBuf::from(
            std::env::var_os("HOME")
                .ok_or("HOME is unset, so the Claude credential file is unknown")?,
        )
        .join(".nanocode"),
    };
    Ok(home.join("claude.json"))
}
