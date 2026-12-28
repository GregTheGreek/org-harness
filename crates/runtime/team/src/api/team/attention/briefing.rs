use super::*;
use std::collections::BTreeSet;

pub(super) const INSTRUCTIONS: &str = r#"For this private owner briefing, a material change worth knowing that requires no action is {"kind":"finding","ref":1}. State the fact, never an imperative. Routine FYIs remain quiet.
Include a "briefing" array beside "items". Explain what shifted across conversations and why it matters to someone returning after a few hours. Group connected developments into terse observations. Paraphrase only grounded information. Omit quotes, private excerpts, draft wording, counts, scanned apps, links and identifiers. Never imply approval, delivery or completion.
Each line is {"section":"hot","refs":[1],"text":"one plain sentence"}. Cite exact numeric changes refs, once each. A covered source is optional supporting evidence only on the same line as the task or draft that covers it. Use hot for proposed work, drafts and personal attention, watching for revisits, heads_up for every finding and nothing else. Give each finding its own line with one reference. Omit lesser details and empty sections. No Markdown, headings or bullets in text. The rendered brief including headings must fit 1000 UTF-16 units. Use [] only when there is nothing material."#;

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
enum Section {
    Hot,
    Watching,
    HeadsUp,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Line {
    section: Section,
    refs: Vec<usize>,
    text: String,
}

fn plain(text: &str) -> bool {
    let after_number = text.trim_start_matches(|c: char| c.is_ascii_digit());
    !text.is_empty()
        && text.trim() == text
        && !text.starts_with(['#', '-', '+', '='])
        && !after_number.starts_with(". ")
        && !after_number.starts_with(") ")
        && !text.contains(['<', '>', '[', ']', '`', '*', '\\', '|', '~'])
        && !text.contains("//")
        && !text.to_ascii_lowercase().contains("www.")
        && !text
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        && !text.match_indices(':').any(|(i, _)| {
            text[..i]
                .rsplit(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')))
                .next()
                .is_some_and(|part| part.starts_with(|c: char| c.is_ascii_alphabetic()))
        })
}

#[derive(Serialize)]
pub(super) struct Brief {
    markdown: String,
    lines: Vec<Bullet>,
}

#[derive(Serialize)]
struct Bullet {
    section: Section,
    text: String,
    sources: Vec<String>,
}

impl Brief {
    pub(super) fn findings(&self) -> impl Iterator<Item = (&str, &str)> {
        self.lines
            .iter()
            .filter(|b| b.section == Section::HeadsUp)
            .flat_map(|b| b.sources.iter().map(|s| (s.as_str(), b.text.as_str())))
    }
}

pub(super) fn render(lines: Vec<Line>, receipts: &[Value]) -> Result<Brief> {
    let mut available = BTreeMap::new();
    let mut sources = BTreeSet::new();
    for (priority, receipt) in receipts.iter().enumerate() {
        let reference = receipt["ref"].as_u64().ok_or(Error::InvalidRecord)?;
        let source = receipt["source"].as_str().ok_or(Error::InvalidRecord)?;
        let section = match receipt["kind"].as_str() {
            Some("draft" | "attention" | "task") => Some(Section::Hot),
            Some("revisit") => Some(Section::Watching),
            Some("finding") => Some(Section::HeadsUp),
            Some("quiet" | "later" | "covered" | "dismissed") => None,
            _ => return Err(Error::InvalidRecord.into()),
        };
        if reference == 0
            || source.len() != 64
            || !source
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
            || !sources.insert(source)
            || available
                .insert(reference, (priority, section, source))
                .is_some()
        {
            return Err(Error::InvalidRecord.into());
        }
    }
    if lines.is_empty() && available.values().any(|(_, section, _)| section.is_some()) {
        return Err(Error::InvalidRecord.into());
    }
    let mut ordered = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for line in lines {
        if (line.section == Section::HeadsUp && line.refs.len() != 1)
            || !plain(&line.text)
            || !seen.insert(
                line.text
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .to_lowercase(),
            )
        {
            return Err(Error::InvalidRecord.into());
        }
        let mut citations = BTreeMap::new();
        let mut anchors = BTreeSet::new();
        let mut required = BTreeSet::new();
        for reference in line.refs {
            let (rank, section, source) = available
                .remove(&(reference as u64))
                .ok_or(Error::InvalidRecord)?;
            let receipt = &receipts[rank];
            let kind = receipt["kind"].as_str().ok_or(Error::InvalidRecord)?;
            let supporting = kind == "covered";
            if supporting {
                required.insert(receipt["by"].as_str().ok_or(Error::InvalidRecord)?);
            } else if section != Some(line.section) {
                return Err(Error::InvalidRecord.into());
            } else if matches!(kind, "task" | "draft") {
                anchors.insert(source);
            }
            citations.insert((supporting, rank), source);
        }
        if !required.is_subset(&anchors) {
            return Err(Error::InvalidRecord.into());
        }
        let (_, priority) = *citations.keys().next().ok_or(Error::InvalidRecord)?;
        ordered.insert((line.section, priority), (line.text, citations));
    }
    if available
        .values()
        .any(|(_, section, _)| *section == Some(Section::HeadsUp))
    {
        return Err(Error::InvalidRecord.into());
    }
    let mut markdown = String::new();
    let mut rendered = Vec::new();
    let mut previous = None;
    for ((section, _), (text, citations)) in ordered {
        if previous != Some(section) {
            if previous.is_some() {
                markdown.push_str("\n\n");
            }
            markdown.push_str(match section {
                Section::Hot => "## What's hot",
                Section::Watching => "## Watching",
                Section::HeadsUp => "## Heads-up",
            });
            previous = Some(section);
        }
        markdown.push_str("\n- ");
        markdown.push_str(&text);
        let sources = citations.into_values().map(str::to_owned).collect();
        rendered.push(Bullet {
            section,
            text,
            sources,
        });
    }
    if markdown.is_empty() {
        markdown.push_str("No material changes in the reviewed items.");
    }
    if markdown.encode_utf16().count() > 1000 {
        return Err(Error::InvalidRecord.into());
    }
    Ok(Brief {
        markdown,
        lines: rendered,
    })
}
