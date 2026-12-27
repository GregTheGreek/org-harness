use super::*;
use std::collections::BTreeSet;

pub(super) const INSTRUCTIONS: &str = r#"Review each ID in session_changes against the selected excerpts and current work. Look for a still-open personal decision, commitment or blocker. Check for later resolution, deferral or a request to stop. A historical question or a suggestion by the assistant alone is insufficient. Stay quiet when uncertain. Include "sessions" alongside "items" in the review, exactly once per listed session, using {"session":"exact id","kind":"attention","reason":"decision"} (or "commitment", "blocker") or {"session":"exact id","kind":"quiet"}. Use items:[] if changes is empty. Never turn a session into a source for a task or reply."#;

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Need {
    Decision,
    Commitment,
    Blocker,
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Origin {
    Source { reference: String, revision: String },
    Conversation { session: SessionId, revision: u64 },
}

#[derive(Deserialize, Serialize)]
pub(super) struct Notice {
    #[serde(flatten)]
    pub origin: Origin,
    reason: Need,
    at_ms: i64,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Review {
    Attention { session: SessionId, reason: Need },
    Quiet { session: SessionId },
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Inbox {
    pub active: BTreeMap<String, Notice>,
    pub muted: BTreeSet<String>,
    seen: BTreeMap<String, u64>,
}

fn key(session: &SessionId) -> String {
    format!("session:{}", session.as_str())
}

#[derive(Serialize, Deserialize)]
pub(super) struct Cursor {
    seen: Option<u64>,
    active: bool,
}
pub(super) type Cursors = BTreeMap<SessionId, Cursor>;

pub(super) fn changes<'a>(
    cursors: &Cursors,
    receipts: impl IntoIterator<Item = &'a recent::Receipt>,
) -> BTreeMap<SessionId, u64> {
    let receipts = receipts.into_iter().collect::<Vec<_>>();
    let changed = receipts.iter().any(|r| {
        r.included
            && cursors
                .get(&r.target.session)
                .is_some_and(|c| c.seen != Some(r.revision))
    });
    receipts
        .into_iter()
        .filter_map(|r| {
            let id = &r.target.session;
            let previous = cursors.get(id)?;
            (r.included && changed && (previous.active || previous.seen != Some(r.revision)))
                .then(|| (id.clone(), r.revision))
        })
        .collect()
}

impl Inbox {
    pub fn raise(&mut self, id: String, origin: Origin, reason: Need, at_ms: i64) -> bool {
        if self
            .active
            .get(&id)
            .is_some_and(|n| n.origin == origin && n.reason == reason)
        {
            return false;
        }
        self.active.insert(
            id,
            Notice {
                origin,
                reason,
                at_ms,
            },
        );
        true
    }

    pub fn restore(&mut self, id: &str) {
        self.seen.remove(id);
    }

    pub fn select(&mut self, policy: &Policy, reset: bool) {
        let selected = |id: &str| {
            policy.review_sessions == Some(true)
                && policy.recent_sessions.iter().any(|s| key(s) == id)
        };
        self.seen.retain(|id, _| !reset && selected(id));
        self.active.retain(|id, notice| {
            !reset && (matches!(notice.origin, Origin::Source { .. }) || selected(id))
        });
    }

    pub fn review(
        &mut self,
        changes: &mut BTreeMap<SessionId, u64>,
        reviews: Vec<Review>,
        now: i64,
    ) -> Result<bool> {
        let mut raised = false;
        for review in reviews {
            let (session, reason) = match review {
                Review::Attention { session, reason } => (session, Some(reason)),
                Review::Quiet { session } => (session, None),
            };
            let revision = changes.remove(&session).ok_or(Error::AccessDenied)?;
            let id = key(&session);
            self.seen.insert(id.clone(), revision);
            if let Some(reason) = reason {
                raised |= self.raise(id, Origin::Conversation { session, revision }, reason, now);
            } else {
                self.active.remove(&id);
            }
        }
        if !changes.is_empty() {
            return Err(Error::InvalidRecord.into());
        }
        Ok(raised)
    }
}

impl State {
    pub(super) fn cursors(&self, policy: &Policy) -> Cursors {
        let changed = self.coverage.as_ref().map(|c| &c.digest) != self.completed_digest.as_ref();
        policy
            .recent_sessions
            .iter()
            .filter_map(|id| {
                let key = key(id);
                if self.inbox.muted.contains(&key) {
                    return None;
                }
                let active = self.inbox.active.contains_key(&key);
                let seen = if active && changed {
                    None
                } else {
                    self.inbox.seen.get(&key).copied()
                };
                Some((id.clone(), Cursor { seen, active }))
            })
            .collect()
    }
}

impl Pending {
    pub(super) fn session_changes(
        &self,
        state: &State,
        policy: &Policy,
    ) -> BTreeMap<SessionId, u64> {
        if policy.review_sessions == Some(true) {
            changes(&state.cursors(policy), &self.recent)
        } else {
            BTreeMap::new()
        }
    }
}

pub(super) const RETIRE: &str = r#"The prior field marks a finding or notice in the private inbox. If a later change directly supersedes the same fact, add "retire":[{"ref":2,"by":1}] beside items. Use the prior finding's context ref and a strictly newer changes ref judged quiet for handled or no_reply. Check the same parties, scope and timing. Keep the prior review on ambiguity or conflicting evidence. Omit retire when unnecessary. Retirement only clears that private list entry."#;
pub(super) const RETIRE_SESSION: &str = r#"A prior finding or notice can also be retired with {"ref":2,"session":"exact id"} when the latest human turn explicitly resolves that same issue in a later, unclipped session in session_changes judged quiet. An assistant's statement alone never qualifies."#;

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(super) enum Retirement {
    Feed { r#ref: usize, by: usize },
    Conversation { r#ref: usize, session: SessionId },
}

impl Pending {
    pub(super) fn retire(
        &self,
        state: &mut State,
        action: Retirement,
        changes: &BTreeMap<SessionId, u64>,
        sessions: &[Review],
        items: &[judgment::Item],
    ) -> Result<Value> {
        let index = match &action {
            Retirement::Feed { r#ref, .. } | Retirement::Conversation { r#ref, .. } => *r#ref,
        };
        let target = self.reference(index)?;
        let at_ms = target.at_ms.ok_or(Error::AccessDenied)?;
        let id = &target.id;
        if self.candidates.contains_key(id) {
            return Err(Error::AccessDenied.into());
        }
        let proof = match action {
            Retirement::Feed { by, .. } => {
                let source = self.reference(by)?;
                if !state.findings.contains_key(id)
                    || source.at_ms.is_none_or(|at| at <= at_ms)
                    || !items.iter().any(|i| {
                        matches!(
                            i,
                            judgment::Item::Quiet {
                                r#ref,
                                reason: judgment::Reason::Handled | judgment::Reason::NoReply
                            } if *r#ref == by
                        )
                    })
                {
                    return Err(Error::AccessDenied.into());
                }
                state.covered.insert(id.clone(), source.clone());
                json!({"source":source.id,"version":source.version})
            }
            Retirement::Conversation { session, .. } => {
                let revision = changes.get(&session).ok_or(Error::AccessDenied)?;
                if !sessions
                    .iter()
                    .any(|s| matches!(s, Review::Quiet { session: id } if id == &session))
                    || !self.recent.iter().any(|r| {
                        r.target.session == session
                            && r.revision == *revision
                            && !r.clipped
                            && r.at_ms.is_some_and(|at| at > at_ms)
                    })
                {
                    return Err(Error::AccessDenied.into());
                }
                json!({"session":session,"revision":revision})
            }
        };
        let kind = if state.findings.remove(id).is_some() {
            "finding"
        } else if let Some(Notice {
            origin: Origin::Source { .. },
            ..
        }) = state.inbox.active.remove(id)
        {
            "notice"
        } else {
            return Err(Error::AccessDenied.into());
        };
        Ok(json!({"source":id,"kind":kind,"by":proof}))
    }
}
