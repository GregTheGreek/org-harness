use super::{Error, collection, rejected};
use crate::crm::semantic::Body;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Kind {
    Text,
    Photo,
    Voice,
    File,
    LinkPreview,
    Poll,
    MemberAdded,
    MemberRemoved,
    JoinedByLink,
    JoinedByRequest,
}
impl Kind {
    pub fn extracted(&self) -> bool {
        matches!(self, Self::Photo | Self::Voice | Self::File)
    }
    pub fn conversational(&self) -> bool {
        matches!(self, Self::Text | Self::LinkPreview | Self::Poll) || self.extracted()
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub id: u32,
    pub kind: Kind,
}
#[derive(Eq, PartialEq)]
pub struct Evidence {
    pub records: Vec<Record>,
    pub bodies: Vec<Body>,
    pub attachments: Vec<(u32, super::media::Attachment)>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    text: String,
    option: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Votes {
    option: String,
    voters: u32,
    chosen: bool,
    correct: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Media {
    LinkEmpty {
        format: u32,
        id: String,
        url: String,
    },
    LinkReady {
        format: u32,
        id: String,
        hash: i32,
        url: String,
        display_url: String,
        title: String,
        description: String,
        site: String,
        author: String,
        auxiliary_media: bool,
        attributes: bool,
    },
    Poll {
        format: u32,
        id: String,
        question: String,
        answers: Vec<Answer>,
        closed: bool,
        multiple_choice: bool,
        quiz: bool,
        public_voters: bool,
        close_period: Option<u32>,
        close_date: Option<u32>,
        minimal: bool,
        total_voters: u32,
        results: Vec<Votes>,
        solution: String,
    },
}
fn present(text: &str) -> bool {
    !text.trim().is_empty()
}
fn identifier(id: &str) -> bool {
    id.parse::<i64>()
        .is_ok_and(|n| n != 0 && n.to_string() == id)
}
impl Media {
    fn project(&self, text: &str) -> Result<(Kind, Vec<String>), Error> {
        let (kind, parts) = match self {
            Self::LinkEmpty { format, id, url }
                if *format == 1 && identifier(id) && present(text) =>
            {
                (Kind::LinkPreview, vec![text.into(), url.clone()])
            }
            Self::LinkReady {
                format,
                id,
                url,
                display_url,
                title,
                description,
                site,
                author,
                attributes,
                ..
            } if *format == 1 && identifier(id) && present(text) && present(url) && !attributes => {
                (
                    Kind::LinkPreview,
                    vec![
                        text.into(),
                        url.clone(),
                        display_url.clone(),
                        title.clone(),
                        description.clone(),
                        site.clone(),
                        author.clone(),
                    ],
                )
            }
            Self::Poll {
                format,
                id,
                question,
                answers,
                minimal,
                total_voters,
                results,
                solution,
                multiple_choice,
                quiz,
                close_period,
                close_date,
                ..
            } if *format == 1
                && identifier(id)
                && present(question)
                && !minimal
                && !quiz
                && close_period.is_none_or(|n| n > 0)
                && close_date.is_none_or(|n| n > 0) =>
            {
                let mut options = BTreeSet::new();
                if answers.is_empty()
                    || answers.iter().any(|a| {
                        !present(&a.text)
                            || a.option.is_empty()
                            || a.option.len() % 2 != 0
                            || !a
                                .option
                                .bytes()
                                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                            || !options.insert(a.option.as_str())
                    })
                {
                    return Err(rejected());
                }
                let mut seen = BTreeSet::new();
                let mut sum = 0_u64;
                for vote in results {
                    if !options.contains(vote.option.as_str())
                        || !seen.insert(&vote.option)
                        || vote.voters > *total_voters
                        || vote.correct
                    {
                        return Err(rejected());
                    }
                    sum = sum
                        .checked_add(u64::from(vote.voters))
                        .ok_or_else(rejected)?;
                }
                if (!multiple_choice && sum != u64::from(*total_voters))
                    || (*multiple_choice && sum < u64::from(*total_voters))
                {
                    return Err(rejected());
                }
                let mut parts = vec![text.into(), question.clone(), solution.clone()];
                parts.extend(answers.iter().map(|a| a.text.clone()));
                (Kind::Poll, parts)
            }
            _ => return Err(rejected()),
        };
        Ok((kind, parts.into_iter().filter(|s| present(s)).collect()))
    }
}
impl Evidence {
    pub fn read(scan: &collection::Scan, response: &Value) -> Result<Self, Error> {
        Self::read_with_media(scan, response, None)
    }
    pub fn read_with_media(
        scan: &collection::Scan,
        response: &Value,
        policy: Option<&super::media::Policy>,
    ) -> Result<Self, Error> {
        let mut attachments = Vec::new();
        let mut records = Vec::new();
        let mut bodies = Vec::new();
        for row in response["messages"].as_array().ok_or_else(rejected)? {
            let id =
                u32::try_from(row["id"].as_u64().ok_or_else(rejected)?).map_err(|_| rejected())?;
            if !scan.messages.iter().any(|m| m.id == id) {
                continue;
            }
            let text = row["text"].as_str().ok_or_else(rejected)?;
            let has_media = row["hasMedia"].as_bool().ok_or_else(rejected)?;
            let kind = if !row["action"].is_null() {
                if has_media
                    || !row["mediaEvidence"].is_null()
                    || present(text)
                    || (!row["mediaType"].is_null() && row["mediaType"] != "MessageMediaEmpty")
                {
                    return Err(rejected());
                }
                match row["action"].as_str() {
                    Some("MessageActionChatAddUser") => Kind::MemberAdded,
                    Some("MessageActionChatDeleteUser") => Kind::MemberRemoved,
                    Some("MessageActionChatJoinedByLink") => Kind::JoinedByLink,
                    Some("MessageActionChatJoinedByRequest") => Kind::JoinedByRequest,
                    _ => return Err(rejected()),
                }
            } else if has_media && row["mediaEvidence"]["kind"] == "attachment" {
                let item = super::media::Attachment::read(
                    &row["mediaEvidence"],
                    policy.ok_or_else(rejected)?,
                )?;
                if row["mediaType"]
                    != if item.media_kind == Kind::Photo {
                        "MessageMediaPhoto"
                    } else {
                        "MessageMediaDocument"
                    }
                {
                    return Err(rejected());
                }
                let kind = item.media_kind.clone();
                bodies.push(Body {
                    id,
                    text: text.into(),
                    fragments: vec![],
                });
                attachments.push((id, item));
                kind
            } else if has_media {
                let media: Media =
                    serde_json::from_value(row["mediaEvidence"].clone()).map_err(|_| rejected())?;
                let (kind, fragments) = media.project(text)?;
                if row["mediaType"]
                    != match kind {
                        Kind::LinkPreview => "MessageMediaWebPage",
                        Kind::Poll => "MessageMediaPoll",
                        _ => return Err(rejected()),
                    }
                {
                    return Err(rejected());
                }
                bodies.push(Body {
                    id,
                    text: serde_json::to_string(
                        &serde_json::json!({"caption":text,"media":media}),
                    )?,
                    fragments,
                });
                kind
            } else {
                if !present(text)
                    || !row["mediaEvidence"].is_null()
                    || (!row["mediaType"].is_null() && row["mediaType"] != "MessageMediaEmpty")
                {
                    return Err(rejected());
                }
                bodies.push(Body {
                    id,
                    text: text.into(),
                    fragments: vec![],
                });
                Kind::Text
            };
            records.push(Record { id, kind });
        }
        Ok(Self {
            records,
            bodies,
            attachments,
        })
    }
}
