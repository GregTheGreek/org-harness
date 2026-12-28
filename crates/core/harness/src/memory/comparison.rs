use super::{MemoryKind, MemoryRecord, MemoryScope, Note, NoteRevision};
use crate::{Error, MemoryId};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Comparison {
    SameText,
    PossibleConflict {
        basis: Basis,
        line: usize,
        other_line: usize,
    },
    Unresolved,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    OppositeInstructions,
    DifferentValues,
}

#[derive(Clone, Copy, Ord, PartialOrd, Eq, PartialEq)]
enum Claim<'a> {
    Instruction(&'a str),
    Field(&'a str),
}

fn claims(document: &str) -> BTreeMap<Claim<'_>, Option<(usize, &str)>> {
    let mut claims = BTreeMap::new();
    for (at, line) in document.lines().enumerate() {
        let text = line.trim().trim_start_matches("- ").trim();
        let item = if let Some((word, rest)) = text.split_once(' ')
            && (word.eq_ignore_ascii_case("always") || word.eq_ignore_ascii_case("never"))
            && !rest.trim().is_empty()
        {
            (
                Claim::Instruction(rest.trim()),
                if word.eq_ignore_ascii_case("always") {
                    "always"
                } else {
                    "never"
                },
            )
        } else if let Some((label, value)) = text.split_once(": ")
            && !label.trim().is_empty()
            && !value.trim().is_empty()
        {
            (Claim::Field(label.trim()), value.trim())
        } else {
            continue;
        };
        claims
            .entry(item.0)
            .and_modify(|v| *v = None)
            .or_insert(Some((at + 1, item.1)));
    }
    claims
}

impl Note {
    pub fn same_text(&self, other: &str) -> bool {
        self.document.lines().eq(other.lines())
    }

    pub fn compare(&self, other: &str) -> Comparison {
        if self.same_text(other) {
            return Comparison::SameText;
        }
        let right = claims(other);
        for (key, value) in claims(&self.document) {
            if let Some((line, left)) = value
                && let Some(Some((other_line, right))) = right.get(&key)
                && left != *right
            {
                return key.conflict(line, *other_line);
            }
        }
        Comparison::Unresolved
    }
}

impl Claim<'_> {
    fn conflict(&self, line: usize, other_line: usize) -> Comparison {
        Comparison::PossibleConflict {
            basis: match self {
                Self::Instruction(_) => Basis::OppositeInstructions,
                Self::Field(_) => Basis::DifferentValues,
            },
            line,
            other_line,
        }
    }
}

#[derive(Serialize)]
pub struct PeerFinding<'a> {
    pub id: &'a MemoryId,
    pub revision: NoteRevision,
    pub finding: Comparison,
}

impl<'a> PeerFinding<'a> {
    fn new(record: &'a MemoryRecord, finding: Comparison) -> Self {
        Self {
            id: &record.id,
            revision: record.revision,
            finding,
        }
    }
}

type Values<'a> = BTreeMap<&'a str, (&'a MemoryRecord, usize)>;

struct Topic<'a> {
    first: &'a MemoryRecord,
    fields: BTreeMap<Claim<'a>, Values<'a>>,
}

#[derive(Default)]
struct Peers<'a> {
    bodies: BTreeMap<Vec<&'a str>, &'a MemoryRecord>,
    titles: BTreeMap<String, Topic<'a>>,
}

pub struct PeerFindings<'a> {
    pub related: Option<PeerFinding<'a>>,
    pub additional: Vec<PeerFinding<'a>>,
}

#[derive(Default)]
pub struct ComparisonIndex<'a> {
    peers: BTreeMap<(&'a MemoryScope, &'a MemoryKind), Peers<'a>>,
}

impl<'a> ComparisonIndex<'a> {
    pub fn observe(&mut self, current: &'a MemoryRecord) -> Result<PeerFindings<'a>, Error> {
        let note = current.note()?;
        let peers = self.peers.entry((&current.space, &note.kind)).or_default();
        let mut found = BTreeMap::new();
        if !note.document.trim().is_empty() {
            let prior = peers
                .bodies
                .entry(note.document.lines().collect())
                .or_insert(current);
            if prior.id != current.id {
                found.insert(&prior.id, PeerFinding::new(prior, Comparison::SameText));
            }
        }
        let title = note
            .title
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let topic = peers.titles.entry(title).or_insert_with(|| Topic {
            first: current,
            fields: BTreeMap::new(),
        });
        for (claim, value) in claims(&note.document) {
            let Some((line, text)) = value else { continue };
            let values = topic.fields.entry(claim).or_default();
            if let Some((_, (prior, other_line))) = values
                .first_key_value()
                .filter(|(v, _)| **v != text)
                .or_else(|| values.last_key_value().filter(|(v, _)| **v != text))
            {
                found
                    .entry(&prior.id)
                    .or_insert_with(|| PeerFinding::new(prior, claim.conflict(line, *other_line)));
            }
            values.entry(text).or_insert((current, line));
        }
        let related = if topic.first.id == current.id {
            None
        } else {
            found.remove(&topic.first.id);
            Some(PeerFinding::new(
                topic.first,
                note.compare(&topic.first.note()?.document),
            ))
        };
        Ok(PeerFindings {
            related,
            additional: found.into_values().collect(),
        })
    }
}
