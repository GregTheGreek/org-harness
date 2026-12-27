use super::{CompactRecord, SourceCoverage, SourceFailure, SourcePage};
use crate::{
    RequestId,
    catalog::{Account, Capability},
};
use serde::Serialize;

#[derive(Clone, Serialize)]
pub struct Request {
    pub id: RequestId,
    pub account: Account,
    pub capability: Capability,
    pub arguments: serde_json::Value,
}

pub enum Step {
    Claim,
    Read,
    Report {
        expected: u64,
        observation: Observation,
    },
}

#[derive(Clone, Serialize)]
pub enum Observation {
    Rejected {
        kind: SourceFailure,
        repair: String,
    },
    Waiting {
        ticket: String,
    },
    Page {
        ticket: String,
        page: SourcePage<CompactRecord>,
    },
}

#[derive(Debug, Eq, PartialEq)]
pub struct Receipt {
    pub revision: u64,
    pub status: Status,
}

#[derive(Debug, Eq, PartialEq)]
pub enum Status {
    Claimed,
    Unconfirmed,
    Rejected {
        kind: SourceFailure,
        repair: String,
    },
    Waiting {
        ticket: String,
    },
    Failed {
        ticket: String,
        kind: SourceFailure,
        repair: String,
        records: Vec<CompactRecord>,
    },
    Results {
        ticket: String,
        coverage: SourceCoverage<CompactRecord>,
    },
}
