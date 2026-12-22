pub mod content;
pub mod media;
use super::{Error, collection};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const COVERAGE: &str = "Complete traversal of the selected completed UTC chat-day in the attached account's available history, confirmed by two matching reads before summarization. No filtered or unavailable rows were accepted. Text-only evidence; deleted/hidden history and changes after collection cannot be recovered or ruled out. Not account-wide, Calendar/member-DM reconciliation, replies-owed, silence or stage evidence. Human confidentiality and accuracy review and the existing writer's separate approval are required.";

pub const CONTENT_COVERAGE: &str = "Complete traversal of the selected completed UTC chat-day in the attached account's available history, confirmed by two matching reads of supported content. Text, link-preview text and full regular-poll aggregates are evidence; URLs, preview images and linked pages were not opened. Routine membership events are counted in traversal but are not business activity or summary evidence. Unsupported attachments, content-bearing service events and partial polls block summarization. Deleted/hidden history and changes after collection cannot be ruled out. Not account-wide, Calendar/member-DM, replies-owed, silence or stage evidence. Human confidentiality and accuracy review and the existing writer's separate approval are required.";

pub fn rejected() -> Error {
    Error::InvalidInput("complete-day coverage withheld: the reader must support coverage pages; gaps, filters, unavailable or unsupported media/service content, changed reads and exhausted budgets are not complete coverage. Captions do not establish attachment contents; membership-only or empty days have no conversational summary. No complete-day summary is available from this attempt; review the attachment and collect under a new ID".into())
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Header {
    pub format: u32,
    pub method: String,
    pub peer: String,
    pub offset_id: u32,
    pub limit: u32,
    pub raw_count: u32,
    pub filtered_count: u32,
    pub unavailable_count: u32,
    pub exhausted: bool,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub header: Header,
    pub messages: Vec<collection::Message>,
}
impl Page {
    pub fn read(response: &Value) -> Result<Self, Error> {
        let header =
            serde_json::from_value(response["coverage"].clone()).map_err(|_| rejected())?;
        let messages = response["messages"]
            .as_array()
            .ok_or_else(rejected)?
            .iter()
            .map(|m| {
                serde_json::from_value(json!({"id":m["id"],"date":m["date"],"out":m["out"]}))
                    .map_err(|_| rejected())
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { header, messages })
    }
    pub fn apply(
        &self,
        scan: &mut collection::Scan,
        policy: &collection::Policy,
    ) -> Result<(), Error> {
        args(scan, policy)?;
        let collection::Progress::Reading {
            offset_id,
            last_date,
        } = scan.progress
        else {
            return Err(rejected());
        };
        let h = &self.header;
        if h.format != 1
            || h.method != "messages.getHistory"
            || h.peer != policy.target(&scan.request.target)?.chat()?
            || h.offset_id != offset_id
            || h.limit != policy.page_items.get()
            || h.raw_count as usize != self.messages.len()
            || h.raw_count > h.limit
            || h.filtered_count != 0
            || h.unavailable_count != 0
            || h.exhausted != self.messages.is_empty()
        {
            return Err(rejected());
        }
        if h.exhausted {
            scan.pages = scan.pages.checked_add(1).ok_or_else(rejected)?;
            scan.progress = collection::Progress::HistoryExhausted {
                offset_id,
                last_date,
            };
        } else {
            scan.page(policy, json!({"messages":self.messages}))
                .map_err(|_| rejected())?;
        }
        Ok(())
    }
}
pub fn args(scan: &collection::Scan, policy: &collection::Policy) -> Result<Vec<String>, Error> {
    if policy.page_items.get() > 100 {
        return Err(rejected());
    }
    let mut args = scan.args(policy)?;
    args.push("--coverage".into());
    Ok(args)
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proof {
    pub pages: Vec<Page>,
    pub confirmation: Vec<Page>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<Vec<content::Record>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extraction: Option<media::Policy>,
}
impl Proof {
    pub fn conversation(&self, scan: &collection::Scan) -> Result<collection::Scan, Error> {
        let mut conversation = scan.clone();
        if let Some(policy) = &self.extraction {
            policy.validate()?;
            if self.content.is_none() {
                return Err(rejected());
            }
        }
        if let Some(content) = &self.content {
            if content.iter().any(|c| {
                c.kind.extracted()
                    && !self.extraction.as_ref().is_some_and(|p| {
                        p.formats.iter().any(|f| match c.kind {
                            content::Kind::Photo => *f == media::Format::Jpeg,
                            content::Kind::Voice => *f == media::Format::Ogg,
                            content::Kind::File => *f != media::Format::Ogg,
                            _ => false,
                        })
                    })
            }) || content.len() != scan.messages.len()
                || content
                    .iter()
                    .zip(&scan.messages)
                    .any(|(c, m)| c.id != m.id)
            {
                return Err(rejected());
            }
            conversation.messages.retain(|m| {
                content
                    .iter()
                    .any(|c| c.id == m.id && c.kind.conversational())
            });
            if conversation.messages.is_empty() {
                return Err(rejected());
            }
        }
        Ok(conversation)
    }
    pub fn validate(&self, receipt: &collection::Receipt) -> Result<(), Error> {
        if self.pages != self.confirmation
            || self.pages.is_empty()
            || self.pages.len() > receipt.policy.max_pages.get() as usize
            || receipt
                .scan
                .request
                .until
                .checked_sub(receipt.scan.request.since)
                != Some(86400)
        {
            return Err(rejected());
        }
        let mut scan =
            collection::Scan::new(receipt.scan.request.clone(), receipt.collected_at_ms)?;
        for page in &self.pages {
            page.apply(&mut scan, &receipt.policy)?;
        }
        self.conversation(&scan)?;
        if scan != receipt.scan || matches!(scan.progress, collection::Progress::Reading { .. }) {
            return Err(rejected());
        }
        Ok(())
    }
}
