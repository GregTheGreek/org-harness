use super::*;
use crate::{ArtifactId, artifacts::ArtifactInfo, catalog::Account};
use std::collections::BTreeSet;

mod quote;
pub use quote::{QuoteBoundary, authored_text};

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReplyParticipants {
    pub aliases: Vec<String>,
    pub reply_to: Vec<String>,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub fold_ascii: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplyAttachment {
    pub id: ArtifactId,
    pub revision: u64,
    pub filename: String,
    pub body_digest: String,
    pub account: AccountId,
}

impl From<&ArtifactInfo> for ReplyAttachment {
    fn from(info: &ArtifactInfo) -> Self {
        Self {
            id: info.id.clone(),
            account: info.account.clone(),
            revision: info.revision,
            filename: info.filename(),
            body_digest: info.body_digest.clone(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    account: AccountId,
    configuration: Revision,
    revision: String,
    omitted: Option<QuoteBoundary>,
    fold_ascii: bool,
    to: Vec<String>,
    exclude: BTreeSet<String>,
    available_cc: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplyEnvelope {
    source: Source,
    pub reply_all: bool,
    pub cc: Vec<String>,
    pub attachments: Vec<ReplyAttachment>,
}

fn identity(raw: &str, fold: bool) -> Result<String, Error> {
    if raw.contains(char::is_control) {
        return Err(transition("invalid participant"));
    }
    let text = raw.trim();
    let text = text
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(')'))
        .and_then(|s| s.split_once("]("))
        .map_or(text, |(_, id)| id.trim());
    let text = if let Some((name, id)) = text.split_once('<') {
        if name.contains(['>', ',', ';']) {
            return Err(transition("supply one participant per entry"));
        }
        id.strip_suffix('>')
            .ok_or_else(|| transition("invalid participant"))?
            .trim()
    } else {
        text
    };
    let id = if text
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("mailto:"))
    {
        text[7..].trim()
    } else {
        text
    };
    if id.is_empty()
        || id.contains(char::is_whitespace)
        || id.contains([',', ';', '<', '>', '[', ']', '(', ')', '?'])
    {
        return Err(transition("supply one adapter-resolved identity per entry"));
    }
    Ok(if fold {
        id.to_ascii_lowercase()
    } else {
        id.to_owned()
    })
}

fn distinct<'a>(
    raw: impl IntoIterator<Item = &'a String>,
    fold: bool,
    exclude: &BTreeSet<String>,
) -> Result<Vec<String>, Error> {
    let mut seen = BTreeSet::new();
    let mut result = Vec::new();
    for token in raw {
        let id = identity(token, fold)?;
        if !exclude.contains(&id) && seen.insert(id.clone()) {
            result.push(id);
        }
    }
    Ok(result)
}

impl ReplyParticipants {
    pub fn envelope(
        &self,
        account: &Account,
        author: &str,
        revision: &str,
        omitted: Option<QuoteBoundary>,
    ) -> Result<ReplyEnvelope, Error> {
        let fold = self.fold_ascii;
        let mut exclude = self
            .aliases
            .iter()
            .map(|v| identity(v, fold))
            .collect::<Result<BTreeSet<_>, _>>()?;
        exclude.insert(identity(&account.self_identity, fold)?);
        let sender = identity(author, fold)?;
        let own = exclude.contains(&sender);
        if own != (author == account.self_identity) {
            return Err(transition(
                "adapter must resolve own author to the selected account identity",
            ));
        }
        let primary = if own {
            &self.to
        } else if self.reply_to.is_empty() {
            std::slice::from_ref(&sender)
        } else {
            &self.reply_to
        };
        let to = distinct(primary, fold, &exclude)?;
        if to.is_empty() || revision.trim().is_empty() {
            return Err(transition(
                "reply needs an external recipient and a source revision",
            ));
        }
        exclude.insert(sender);
        exclude.extend(to.iter().cloned());
        for id in &self.reply_to {
            exclude.insert(identity(id, fold)?);
        }
        let available_cc = distinct(self.to.iter().chain(&self.cc), fold, &exclude)?;
        Ok(ReplyEnvelope {
            source: Source {
                account: account.id.clone(),
                configuration: account.configuration.clone(),
                revision: revision.into(),
                omitted,
                fold_ascii: fold,
                to,
                exclude,
                available_cc,
            },
            reply_all: false,
            cc: vec![],
            attachments: vec![],
        })
    }
}

impl ReplyEnvelope {
    pub fn to(&self) -> &[String] {
        &self.source.to
    }

    pub fn configure(
        &mut self,
        reply_all: bool,
        cc: &[String],
        attachments: Vec<ReplyAttachment>,
    ) -> Result<(), Error> {
        let inferred = if reply_all {
            self.source.available_cc.as_slice()
        } else {
            &[]
        };
        let merged = distinct(
            cc.iter().chain(inferred),
            self.source.fold_ascii,
            &self.source.exclude,
        )?;
        let mut seen = BTreeSet::new();
        for file in &attachments {
            if file.revision == 0
                || !seen.insert((&file.account, &file.id))
                || file.filename.is_empty()
                || file.filename.contains(['/', '\\'])
                || file.filename.contains(char::is_control)
                || file.body_digest.len() != 64
                || !file.body_digest.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(transition("invalid or duplicate reply attachment"));
            }
        }
        self.reply_all = reply_all;
        self.cc = merged;
        self.attachments = attachments;
        Ok(())
    }

    pub(super) fn validate(&self, account: &AccountId) -> Result<(), Error> {
        let src = &self.source;
        if account != &src.account
            || src.revision.trim().is_empty()
            || src.to.is_empty()
            || !src.to.iter().all(|id| src.exclude.contains(id))
            || src.to != distinct(&src.to, src.fold_ascii, &BTreeSet::new())?
            || src.available_cc != distinct(&src.available_cc, src.fold_ascii, &src.exclude)?
        {
            return Err(Error::InvalidRecord);
        }
        let mut checked = self.clone();
        checked.configure(self.reply_all, &self.cc, self.attachments.clone())?;
        if &checked != self {
            return Err(Error::InvalidRecord);
        }
        Ok(())
    }
    pub(super) fn same_source(&self, other: &Self) -> bool {
        self.source == other.source
    }
    pub(super) fn bound(&self, revision: &Revision) -> bool {
        &self.source.configuration == revision
    }
}

impl Destination {
    pub(crate) fn heading(self) -> Self {
        match self {
            Self::AddressedReply {
                conversation,
                parent_message,
                ..
            } => Self::Reply {
                conversation,
                parent_message,
            },
            other => other,
        }
    }

    pub fn thread(&self) -> Option<(&str, &str)> {
        match self {
            Self::AddressedReply {
                conversation,
                parent_message,
                ..
            }
            | Self::Reply {
                conversation,
                parent_message,
            } => Some((conversation, parent_message)),
            Self::NewMessage { .. } => None,
        }
    }
}
