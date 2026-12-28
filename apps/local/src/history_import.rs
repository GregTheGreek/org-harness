use crate::{
    Result,
    service::{self, Policy},
};
use nanocode::gates::{
    self,
    log::{Head, Session},
};
use nanocode_store_sqlite::{Sqlite, Synchronous};
use remorse::{
    AccountId, Error, PrincipalId, RequestId, SessionId, SessionRegistry,
    history::{OperatorInputs, export},
    organization::OrganizationStore,
    records::{Command, HistoryMessage, RecordStore},
};
use serde::Serialize;
use std::{num::NonZeroU32, path::Path, sync::Arc, time::Duration};

#[derive(Serialize)]
pub(crate) struct ScanResult {
    session: SessionId,
    through_seq: u64,
    available_through_seq: u64,
    compacted_before_seq: Option<u64>,
    messages_seen: usize,
    pub(crate) more_available: bool,
}

#[derive(Default)]
pub(crate) struct Rotation {
    last: Option<SessionId>,
    pending: Option<SessionId>,
}

pub(crate) async fn scan_next(
    root: &Path,
    policy: &Policy,
    sql: Arc<Sqlite>,
    member: &PrincipalId,
    rotation: &mut Rotation,
) -> Result<()> {
    let sessions = sessions(root, policy, sql.clone(), member).await?;
    let selected = rotation
        .pending
        .as_ref()
        .filter(|id| sessions.contains(id))
        .or_else(|| {
            sessions
                .iter()
                .find(|id| rotation.last.as_ref().is_none_or(|last| *id > last))
        })
        .or_else(|| sessions.first())
        .cloned();
    let Some(session) = selected else {
        rotation.pending = None;
        return Ok(());
    };
    let result = scan(root, policy, sql, member, &session).await;
    rotation.last = Some(session.clone());
    rotation.pending = match &result {
        Ok(Some(result)) if result.more_available => Some(session),
        _ => None,
    };
    result.map(|_| ())
}

fn coverage(after: u64, head: Head) -> Result<Option<(u64, Option<u64>)>> {
    if head.root > head.last || after > head.last {
        return Err("history is older than its saved checkpoint or has an invalid root; restore the correct state directory before importing".into());
    }
    if after == head.last {
        return Ok(None);
    }
    i64::try_from(head.last)
        .map_err(|_| "history sequence exceeds the query engine's supported range")?;
    let compacted = (head.root > after && head.root > 0).then_some(head.root);
    Ok(Some((after.max(head.first().saturating_sub(1)), compacted)))
}

async fn access(policy: &Policy, sql: Arc<Sqlite>, member: &PrincipalId) -> Result<remorse::Scope> {
    let directory =
        OrganizationStore::open(sql, policy.scope.clone(), policy.workspace_bytes).await?;
    Ok(directory.load().await?.access(member)?.scope().clone())
}

pub(crate) async fn sessions(
    root: &Path,
    policy: &Policy,
    sql: Arc<Sqlite>,
    member: &PrincipalId,
) -> Result<Vec<SessionId>> {
    if !root.join("operator-runtime").exists() {
        return Ok(vec![]);
    }
    let scope = access(policy, sql.clone(), member).await?;
    let roles = crate::roles::open(sql.clone(), policy).await?;
    let registry = SessionRegistry::open(sql).await?;
    let ids = registry.sessions(&scope, policy.workspace_bytes).await?;
    let mut result = Vec::new();
    for id in ids {
        let binding = registry.load(&scope, &id).await?;
        if crate::roles::is_operator_binding(&roles, &binding).await? {
            result.push(id);
        }
    }
    Ok(result)
}

pub(crate) async fn scan(
    root: &Path,
    policy: &Policy,
    sql: Arc<Sqlite>,
    member: &PrincipalId,
    session: &SessionId,
) -> Result<Option<ScanResult>> {
    if !root.join("operator-runtime").exists() {
        return Err("retained operator history is unavailable".into());
    }
    let scope = access(policy, sql.clone(), member).await?;
    let registry = SessionRegistry::open(sql.clone()).await?;
    let binding = registry.load(&scope, session).await?;
    let roles = crate::roles::open(sql.clone(), policy).await?;
    if !crate::roles::is_operator_binding(&roles, &binding).await? {
        return Err("the selected session is not a recognized foreground operator session; no history was imported".into());
    }
    let records = RecordStore::open(
        sql.clone(),
        scope.clone(),
        AccountId::new("local-imports")?,
        policy.workspace_bytes,
    )
    .await?;
    let state = records.load().await?;
    if !state.learning_enabled {
        return Ok(None);
    }
    let after = state
        .history
        .get(session)
        .map_or(0, |checkpoint| checkpoint.through_seq);
    let page = nanocode_platform::timeout(
        Duration::from_millis(policy.request_timeout_ms.get()),
        read_page(root, policy, sql.clone(), binding, after),
    )
    .await
    .map_err(|_| "history read timed out; no checkpoint was advanced")??;
    let Some((available, compacted, through, messages)) = page else {
        return Ok(None);
    };
    let messages_seen = messages.len();
    let command = Command::CaptureHistory {
        session: session.clone(),
        after_seq: after,
        through_seq: through,
        available_through_seq: available,
        compacted_before_seq: compacted,
        messages,
    };
    let saved = nanocode_platform::timeout(
        Duration::from_millis(policy.request_timeout_ms.get()),
        async {
            loop {
                if access(policy, sql.clone(), member).await? != scope {
                    return Err::<
                        Option<remorse::records::ScopeRecords>,
                        Box<dyn std::error::Error + Send + Sync>,
                    >(
                        "member access changed; history was not imported".into()
                    );
                }
                let mut latest = records.load().await?;
                if !latest.learning_enabled {
                    return Ok(None);
                }
                latest.apply(command.clone(), service::now()?)?;
                match records.save(&latest).await {
                    Ok(saved) => break Ok(Some(saved)),
                    Err(Error::RevisionConflict) => nanocode_executor::yield_now().await,
                    Err(error) => break Err(error.into()),
                }
            }
        },
    )
    .await??;
    let Some(saved) = saved else {
        return Ok(None);
    };
    Ok(Some(ScanResult {
        session: session.clone(),
        through_seq: through,
        available_through_seq: available,
        compacted_before_seq: saved.history[session].compacted_before_seq,
        messages_seen,
        more_available: through < available,
    }))
}

async fn read_page(
    root: &Path,
    policy: &Policy,
    sql: Arc<Sqlite>,
    binding: remorse::SessionBinding,
    after: u64,
) -> Result<Option<(u64, Option<u64>, u64, Vec<HistoryMessage>)>> {
    let session = binding.session();
    let gates = gates::home_gates(&root.join("operator-runtime")).await?;
    let gate_session = Session::new(session.as_str());
    let tip = gates
        .tip(&gate_session)
        .await?
        .ok_or("operator session has no committed history; no coverage was recorded")?;
    let Some((start_after, compacted)) = coverage(after, tip.head)? else {
        return Ok(None);
    };
    let mut window = policy.memory_page_items;
    let mut page = loop {
        let result = export::read_inputs(
            &*gates,
            session.clone(),
            start_after,
            window,
            policy.request_bytes,
        )
        .await;
        match result {
            Ok(page)
                if page
                    .entries
                    .iter()
                    .filter(|m| m.content.human().is_some())
                    .count()
                    <= policy.memory_page_items.get() as usize =>
            {
                break page;
            }
            _ if window.get() > 1 => {
                window = NonZeroU32::new(window.get() / 2).ok_or(Error::InvalidRecord)?
            }
            Err(error) => {
                return Err(
                    format!("history read failed ({error}); no checkpoint was advanced").into(),
                );
            }
            Ok(_) => {
                return Err("history gate exceeds item policy; no checkpoint was advanced".into());
            }
        }
    };
    if !page.inputs_complete() || page.available != tip.head.last {
        return Err(
            "history has unsupported or incomplete inputs; no checkpoint was advanced".into(),
        );
    }
    let through = page.through;
    OperatorInputs::open(sql, binding.clone(), policy.workspace_bytes)
        .await?
        .verify(&mut page)
        .await?;
    if !page.inputs_complete() {
        return Err(
            "history input lacks a matching foreground receipt; no checkpoint was advanced".into(),
        );
    }
    let mut messages = Vec::new();
    for message in page.entries {
        let Some((request, text)) = message.content.human() else {
            continue;
        };
        messages.push(HistoryMessage {
            request: RequestId::new(request)?,
            seq: message.seq,
            at_ms: message.at_ms.map(i64::try_from).transpose()?,
            content: text.to_owned(),
        });
    }
    if gates.tip(&gate_session).await? != Some(tip) {
        return Err("history changed while being read; no checkpoint was advanced".into());
    }
    Ok(Some((tip.head.last, compacted, through, messages)))
}

pub fn run(root: &Path, member: &str, session: Option<&str>) -> Result<()> {
    if std::env::var("HISTORY_IMPORT_AUTHORIZE").as_deref()
        != Ok("copy-retained-user-prompts-for-review")
    {
        return Err("set HISTORY_IMPORT_AUTHORIZE=copy-retained-user-prompts-for-review to authorize copying retained user prompts into private review sources".into());
    }
    let policy: Policy = serde_json::from_slice(&std::fs::read(
        root.join(crate::service::files(root)?.config),
    )?)?;
    let member = PrincipalId::new(member)?;
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(crate::service::files(root)?.lock))?;
    lock.try_lock()
        .map_err(|_| "stop the server or operator before importing history")?;
    nanocode_executor::Builder::new_current_thread().enable_all().build()?.block_on(async {
        let sql = Arc::new(Sqlite::exclusive(&root.join(crate::service::files(root)?.database), Synchronous::Full)?);
        let result: Result<()> = async {
            if let Some(session) = session {
                let session = SessionId::new(session)?;
                match scan(root, &policy, sql.clone(), &member, &session).await? {
                    Some(result) => println!("{}", serde_json::to_string_pretty(&result)?),
                    None => {
                        let scope = access(&policy, sql.clone(), &member).await?;
                        let records = RecordStore::open(sql.clone(), scope, AccountId::new("local-imports")?, policy.workspace_bytes).await?;
                        if records.load().await?.learning_enabled {
                            println!("No new available history was copied; existing checkpoints remain unchanged.");
                        } else {
                            println!("Learning is paused; no history was copied and no checkpoint was advanced.");
                        }
                    },
                }
            } else {
                println!("{}", serde_json::to_string_pretty(&sessions(root, &policy, sql.clone(), &member).await?)?);
            }
            Ok(())
        }.await;
        sql.close().await?;
        result
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use nanocode::gates::log::{self, Content, Entry, GateStore, InputClass, ValueKind};
    #[test]
    fn single_gate_recovers_complete_chunked_input_and_rejects_corrupt_rows() -> Result<()> {
        nanocode_executor::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(async {
                let session = Session::new("history-test");
                let mut frame = Vec::new();
                log::put_var(&mut frame, 7);
                frame.extend_from_slice(b"request");
                log::put_var(&mut frame, 0);
                log::put_var(&mut frame, 0);
                log::put_var(&mut frame, 2);
                frame.extend_from_slice(b"{}");
                frame.extend_from_slice(br#"{"instruction":"a complete message"}"#);
                let hash = log::hash(&frame);
                let content = Content::Chunks {
                    total: u64::try_from(frame.len())?,
                    chunks: vec![log::ChunkRef {
                        hash,
                        len: u64::try_from(frame.len())?,
                    }],
                };
                let policy = Policy::local()?;
                for case in [
                    "valid",
                    "corrupt",
                    "wrong_id",
                    "unknown_time",
                    "external",
                    "wrong_length",
                ] {
                    let store = log::MemoryGates::new();
                    let head = store.claim(&session).await?;
                    let mut entries = vec![
                        Entry::Value {
                            what: ValueKind::Time,
                            bytes: 123_u64.to_le_bytes().to_vec(),
                        },
                        Entry::Input {
                            class: InputClass::Prompt,
                            id: gates::prompt_id("request"),
                            content: content.clone(),
                        },
                    ];
                    match case {
                        "wrong_id" => {
                            if let Entry::Input { id, .. } = &mut entries[1] {
                                *id = [0; log::ID_BYTES]
                            }
                        }
                        "unknown_time" => {
                            entries.remove(0);
                        }
                        "external" => {
                            if let Entry::Input { content, .. } = &mut entries[1] {
                                *content = Content::Same { seq: 0, entry: 0 }
                            }
                        }
                        "wrong_length" => {
                            if let Entry::Input {
                                content: Content::Chunks { total, .. },
                                ..
                            } = &mut entries[1]
                            {
                                *total += 1
                            }
                        }
                        _ => (),
                    }
                    let row = log::ChunkRow {
                        hash,
                        body: if case == "corrupt" {
                            b"wrong".to_vec()
                        } else {
                            frame.clone()
                        },
                    };
                    let gate = log::encode(
                        session.key(),
                        log::Header {
                            kind: log::Kind::Effect,
                            epoch: head.epoch,
                            seq: head.next(),
                            turn: 1,
                        },
                        &entries,
                        vec![row],
                        log::Codec::Plain,
                    )?;
                    store
                        .append(&session, head, &gate)
                        .await
                        .map_err(|error| format!("append failed: {error:?}"))?;
                    let result = export::read_inputs(
                        &store,
                        SessionId::new("history-test")?,
                        0,
                        policy.memory_page_items,
                        policy.request_bytes,
                    )
                    .await;
                    match case {
                        "valid" | "unknown_time" => {
                            let page = result?;
                            assert_eq!(page.entries.len(), 1);
                            assert_eq!(
                                page.entries[0].content.human(),
                                Some(("request", "a complete message"))
                            );
                            assert_eq!(page.entries[0].at_ms, (case == "valid").then_some(123));
                        }
                        "wrong_id" | "external" => assert!(!result?.inputs_complete()),
                        _ => assert!(result.is_err()),
                    }
                }
                Ok(())
            })
    }

    #[test]
    fn retained_history_marks_possible_compaction_gaps_and_rejects_rewound_logs() -> Result<()> {
        let initial = Head {
            root: 0,
            last: 12,
            ..Head::default()
        };
        assert_eq!(coverage(0, initial)?, Some((0, None)));
        let compacted = Head { root: 8, ..initial };
        assert_eq!(coverage(0, compacted)?, Some((7, Some(8))));
        assert_eq!(coverage(6, compacted)?, Some((7, Some(8))));
        assert_eq!(coverage(10, compacted)?, Some((10, None)));
        assert_eq!(coverage(12, compacted)?, None);
        assert!(coverage(13, compacted).is_err());
        assert!(
            coverage(
                0,
                Head {
                    root: 13,
                    ..initial
                }
            )
            .is_err()
        );
        Ok(())
    }
}
