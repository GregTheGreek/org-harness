use super::*;
use crate::model;
use nanocode::claude::transport::{
    HttpError, HttpFuture, HttpRequest, HttpResponse, HttpTransport,
};
use nanocode_http::types::{HeaderMap, HeaderValue, StatusCode};
use remorse::actions::{ActionState, Destination, MessageDraft};
use serde_json::{Value, json};
use std::sync::atomic::Ordering;

#[derive(Clone, Copy)]
enum Phase {
    Revise,
    Dismiss,
    Inspect,
}

struct Model {
    phase: Phase,
    calls: Arc<AtomicU64>,
    version: &'static str,
}

struct SeedModel(Arc<AtomicU64>);
impl HttpTransport for SeedModel {
    fn post(
        &self,
        request: HttpRequest,
    ) -> HttpFuture<'_, std::result::Result<HttpResponse, HttpError>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            if !request
                .body
                .contains("This composition permits observation only")
            {
                return Err(model::invalid("missing original pinned role policy"));
            }
            let mut headers = HeaderMap::new();
            headers.insert(
                "content-type",
                HeaderValue::from_static("text/event-stream"),
            );
            Ok(HttpResponse::new(
                StatusCode::OK,
                headers,
                Box::pin(nanocode_sync::stream::once(async move {
                    Ok(model::answer("Initial legacy answer").into_bytes())
                })),
            ))
        })
    }
}

impl HttpTransport for Model {
    fn post(
        &self,
        request: HttpRequest,
    ) -> HttpFuture<'_, std::result::Result<HttpResponse, HttpError>> {
        let count = self.calls.fetch_add(1, Ordering::SeqCst);
        let phase = self.phase;
        let version = self.version;
        Box::pin(async move {
            let body: Value = serde_json::from_str(&request.body)?;
            let wire = body.to_string();
            let contexts: Vec<Value> = body["messages"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|message| message["content"].as_array())
                .flatten()
                .filter_map(|part| part["text"].as_str())
                .flat_map(str::lines)
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .filter(|value| value.get("pinned_revision").is_some())
                .collect();
            let current = contexts
                .last()
                .ok_or_else(|| model::invalid("missing turn context"))?;
            let (revision, status, context_count) = match phase {
                Phase::Revise => (1, "pending_review", 1),
                Phase::Dismiss => (2, "pending_review", 2),
                Phase::Inspect => (3, "dismissed", 1),
            };
            if current["account_actions"]["entries"]
                .as_array()
                .is_none_or(|entries| entries.len() != 1)
                || current["account_actions"]["entries"][0]["id"] != "existing-draft"
                || current["account_actions"]["entries"][0]["revision"] != revision
                || current["account_actions"]["entries"][0]["status"] != status
                || current["account_actions"]["entries"][0]["task"] != "earlier-task"
                || current["pinned_revision"] != version
                || contexts.len() != context_count
                || current.to_string().contains("BODY_REQUIRES_READ")
                || wire.contains("OTHER_MEMBER_SECRET")
                || current.to_string().contains("OTHER_ACCOUNT_SECRET")
                || !wire.contains("Installed organizational workflow")
                || !wire.contains("same action ID")
                || !wire.contains("Never ask members to approve or manage memory")
            {
                return Err(model::invalid(
                    "incorrect workflow, scope, draft index or prompt lifetime",
                ));
            }
            let system = body["system"]
                .as_array()
                .ok_or_else(|| model::invalid("missing native prompt"))?;
            for original in nanocode::claude::upstream::system_blocks() {
                let text = original["text"]
                    .as_str()
                    .ok_or_else(|| model::invalid("invalid upstream block"))?;
                if !system.iter().any(|block| {
                    block["text"]
                        .as_str()
                        .is_some_and(|part| part.contains(text))
                }) {
                    return Err(model::invalid("replaced the authentic native prompt"));
                }
            }
            let response = match (phase, count) {
                (Phase::Revise, 0) => {
                    if wire.contains("OLD_BODY_REQUIRES_READ") {
                        return Err(model::invalid("draft body injected before retrieval"));
                    }
                    tool(
                        "const current = await tools.actions_read({id:'existing-draft'}); if (current.revision !== 1) throw new Error('stale action'); const updated = await tools.actions_revise({id:current.id,revision:current.revision,body:'REVISED_BODY_REQUIRES_READ'}); text(JSON.stringify(updated));",
                    )
                }
                (Phase::Revise, 1) => {
                    if !wire.contains("REVISED_BODY_REQUIRES_READ")
                        || !wire.contains("\\\"revision\\\":2")
                    {
                        return Err(model::invalid("revision receipt missing from native loop"));
                    }
                    model::answer("Revised existing-draft for review. It remains unsent.")
                }
                (Phase::Dismiss, 0) => tool(
                    "const current = await tools.actions_read({id:'existing-draft'}); if (current.revision !== 2) throw new Error('stale action'); const withdrawn = await tools.actions_dismiss({id:current.id,revision:current.revision,reason:'User explicitly canceled this draft'}); text(JSON.stringify(withdrawn));",
                ),
                (Phase::Dismiss, 1) => {
                    if !wire.contains("\\\"status\\\":\\\"dismissed\\\"")
                        || !wire.contains("\\\"revision\\\":3")
                    {
                        return Err(model::invalid("dismissal receipt missing from native loop"));
                    }
                    model::answer("Withdrew existing-draft. Nothing was sent.")
                }
                (Phase::Inspect, 0) => {
                    if wire.contains("OLD_BODY_REQUIRES_READ")
                        || wire.contains("REVISED_BODY_REQUIRES_READ")
                    {
                        return Err(model::invalid(
                            "new session received draft bodies through metadata",
                        ));
                    }
                    model::answer("The earlier draft is withdrawn. No duplicate was created.")
                }
                _ => return Err(model::invalid("unexpected model dispatch")),
            };
            let mut headers = HeaderMap::new();
            headers.insert(
                "content-type",
                HeaderValue::from_static("text/event-stream"),
            );
            Ok(HttpResponse::new(
                StatusCode::OK,
                headers,
                Box::pin(nanocode_sync::stream::once(async move {
                    Ok(response.into_bytes())
                })),
            ))
        })
    }
}

fn tool(code: &str) -> String {
    model::events(
        json!({"type":"tool_use","id":"toolu_workflow","name":"exec","input":{}}),
        json!({"type":"input_json_delta","partial_json":json!({"code":code}).to_string()}),
        "tool_use",
    )
}

fn client(phase: Phase, calls: Arc<AtomicU64>, version: &'static str) -> Result<ClaudeClient> {
    Ok(ClaudeClient::messages_api(
        "http://scripted.invalid/v1",
        "synthetic-no-provider-key",
        Duration::from_secs(15),
        Duration::from_secs(15),
    )?
    .with_transport(Model {
        phase,
        calls,
        version,
    }))
}

async fn seed(root: &Path, policy: &Policy) -> Result<()> {
    nanocode_executor::fs::create_dir_all(root).await?;
    let sql = Arc::new(Sqlite::open(
        &root.join("remorse.sqlite"),
        Synchronous::Full,
    )?);
    let store = ActionStore::open(sql.clone()).await?;
    let message = MessageDraft {
        account: AccountId::new("local-imports")?,
        destination: Destination::NewMessage {
            recipient: "client@example.invalid".into(),
        },
        body: "OLD_BODY_REQUIRES_READ".into(),
    };
    store
        .scoped(policy.scope.clone())
        .prepare(
            remorse::ActionId::new("existing-draft")?,
            SessionId::new("earlier-session")?,
            TaskId::new("earlier-task")?,
            message.clone(),
        )
        .await?;
    let mut other_account = message.clone();
    other_account.account = AccountId::new("other-account")?;
    other_account.destination = Destination::NewMessage {
        recipient: "OTHER_ACCOUNT_SECRET".into(),
    };
    store
        .scoped(policy.scope.clone())
        .prepare(
            remorse::ActionId::new("other-account")?,
            SessionId::new("earlier-session")?,
            TaskId::new("earlier-task")?,
            other_account,
        )
        .await?;
    let other = remorse::Scope::new(
        policy.scope.organization().clone(),
        PrincipalId::new("other")?,
        policy.scope.project().clone(),
    );
    let mut secret = message;
    secret.body = "OTHER_MEMBER_SECRET".into();
    store
        .scoped(other)
        .prepare(
            remorse::ActionId::new("private")?,
            SessionId::new("other-session")?,
            TaskId::new("other-task")?,
            secret,
        )
        .await?;
    drop(store);
    sql.close().await?;
    Ok(())
}

#[test]
fn native_operator_revises_then_withdraws_the_same_cross_session_draft() -> Result<()> {
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let root = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../output/operator-workflow")
                .join(nanocode_platform::uuid_v4().to_string());
            let policy = Policy::local()?;
            seed(&root, &policy).await?;
            let mut session = None;
            for (phase, prompt, expected_calls) in [
                (
                    Phase::Revise,
                    "Tighten the existing draft without duplicating it.",
                    2,
                ),
                (Phase::Dismiss, "Cancel that draft. I no longer want it.", 2),
                (Phase::Inspect, "What happened to my earlier draft?", 1),
            ] {
                let calls = Arc::new(AtomicU64::new(0));
                turn(
                    &root,
                    policy.clone(),
                    policy.scope.principal().clone(),
                    session.clone(),
                    remorse::RoleId::new("executive")?,
                    prompt.into(),
                    client(phase, calls.clone(), "role2.1.executive")?,
                    ClaudeModel::Haiku55,
                    NonZeroU32::new(128).unwrap(),
                    run::policy(15_000, policy.request_bytes.get())?,
                    false,
                )
                .await?;
                assert_eq!(calls.load(Ordering::SeqCst), expected_calls);
                let sql = Arc::new(Sqlite::open(
                    &root.join("remorse.sqlite"),
                    Synchronous::Full,
                )?);
                let registry = SessionRegistry::open(sql.clone()).await?;
                let sessions = registry
                    .sessions(&policy.scope, policy.request_bytes)
                    .await?;
                session = if matches!(phase, Phase::Revise) {
                    Some(sessions[0].clone())
                } else {
                    None
                };
                let store = ActionStore::open(sql.clone()).await?;
                let actions = store
                    .scoped(policy.scope.clone())
                    .list(policy.workspace_bytes)
                    .await?;
                assert_eq!(actions.len(), 2);
                let draft = actions
                    .iter()
                    .find(|action| action.id.as_str() == "existing-draft")
                    .unwrap();
                assert_eq!(draft.message.body, "REVISED_BODY_REQUIRES_READ");
                assert_eq!(
                    draft.revision,
                    if matches!(phase, Phase::Revise) { 2 } else { 3 }
                );
                if !matches!(phase, Phase::Revise) {
                    assert!(matches!(draft.state, ActionState::Dismissed { .. }));
                }
                drop((registry, store));
                sql.close().await?;
            }
            Ok(())
        })
}

#[test]
fn native_operator_reopens_a_legacy_binding_without_rewriting_its_policy() -> Result<()> {
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let root = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../output/operator-legacy")
                .join(nanocode_platform::uuid_v4().to_string());
            let policy = Policy::local()?;
            seed(&root, &policy).await?;
            let binding = SessionBinding::new(
                SessionId::new("legacy-session")?,
                ContextSnapshot::new(
                    policy.scope.clone(),
                    TaskId::new("legacy-session")?,
                    AccountId::new("local-imports")?,
                    Revision::new(PromptVersion::V1.revision())?,
                    vec![],
                    LegacyRole::Executive.policy(PromptVersion::V1),
                )?,
            );
            let sql = Arc::new(Sqlite::open(
                &root.join("remorse.sqlite"),
                Synchronous::Full,
            )?);
            let registry = SessionRegistry::open(sql.clone()).await?;
            registry.register(&binding).await?;
            let calls = Arc::new(AtomicU64::new(0));
            let (sessions, logs) = gates::gate_sessions(
                gates::home_gates(&root.join("operator-runtime")).await?,
                Arc::new(gates::ClaudeExtract::new(Vec::new())),
            );
            let seed_calls = Arc::new(AtomicU64::new(0));
            let runtime = remorse::compose_claude(
                &binding,
                client(Phase::Revise, calls.clone(), PromptVersion::V1.revision())?
                    .with_transport(SeedModel(seed_calls.clone())),
                ClaudeModel::Haiku55,
                Thinking::Low,
                Arc::clone(logs.facts()),
                None,
            )
            .await?;
            let (agent, _) = runtime
                .spawn()
                .session_id(binding.session().as_str())
                .build()
                .await?;
            agent
                .prompt("Initial legacy user turn")
                .await?
                .result()
                .await?;
            agent.flush().await?;
            runtime.shutdown().await?;
            assert_eq!(seed_calls.load(Ordering::SeqCst), 1);
            assert_eq!(calls.load(Ordering::SeqCst), 0);
            drop((agent, runtime, sessions, logs, registry));
            sql.close().await?;
            turn(
                &root,
                policy.clone(),
                policy.scope.principal().clone(),
                Some(binding.session().clone()),
                remorse::RoleId::new("executive")?,
                "Tighten the existing draft".into(),
                client(Phase::Revise, calls.clone(), PromptVersion::V1.revision())?,
                ClaudeModel::Haiku55,
                NonZeroU32::new(128).unwrap(),
                run::policy(15_000, policy.request_bytes.get())?,
                false,
            )
            .await?;
            assert_eq!(calls.load(Ordering::SeqCst), 2);
            let sql = Arc::new(Sqlite::open(
                &root.join("remorse.sqlite"),
                Synchronous::Full,
            )?);
            let registry = SessionRegistry::open(sql.clone()).await?;
            assert_eq!(
                registry.load(&policy.scope, binding.session()).await?,
                binding
            );
            drop(registry);
            sql.close().await?;
            Ok(())
        })
}

#[test]
fn operator_recognizes_pinned_roles_and_legacy_policies_without_accepting_drift() -> Result<()> {
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            use crate::roles::{for_binding, is_operator_binding, latest};
            use remorse::{Error, RoleId, organization::Membership, roles::RoleDraft};
            let root = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../output/operator-roles")
                .join(nanocode_platform::uuid_v4().to_string());
            std::fs::create_dir_all(&root)?;
            let policy = Policy::local()?;
            let sql = Arc::new(Sqlite::open(
                &root.join("remorse.sqlite"),
                Synchronous::Full,
            )?);
            let roles = crate::roles::open(sql.clone(), &policy).await?;
            let session = |revision: Revision, text: String| -> Result<SessionBinding> {
                Ok(SessionBinding::new(
                    SessionId::new("session")?,
                    ContextSnapshot::new(
                        policy.scope.clone(),
                        TaskId::new("session")?,
                        AccountId::new("local-imports")?,
                        revision,
                        vec![],
                        text,
                    )?,
                ))
            };
            for version in [PromptVersion::V1, PromptVersion::V2] {
                for role in [LegacyRole::Executive, LegacyRole::BusinessDevelopment] {
                    let binding =
                        session(Revision::new(version.revision())?, role.policy(version))?;
                    assert!(is_operator_binding(&roles, &binding).await?);
                    let drifted = session(
                        Revision::new(version.revision())?,
                        "Same version, different policy".into(),
                    )?;
                    assert!(!is_operator_binding(&roles, &drifted).await?);
                }
            }
            let ids: Vec<_> = roles.list().await?.into_iter().map(|r| r.id).collect();
            assert_eq!(
                ids,
                [
                    RoleId::new("business-development")?,
                    RoleId::new("executive")?
                ]
            );
            let executive = latest(&roles, &RoleId::new("executive")?).await?;
            assert!(
                !executive
                    .policy
                    .contains("There is no send, external account")
            );
            assert!(!executive.policy.contains("memory_apply_correction"));
            assert!(executive.policy.contains("accountable Chief of Staff"));
            assert_eq!(
                for_binding(
                    &roles,
                    &session(executive.revision.clone(), executive.policy.clone())?
                )
                .await?,
                executive
            );

            let mut organization =
                OrganizationStore::open(sql.clone(), policy.scope.clone(), policy.workspace_bytes)
                    .await?
                    .load()
                    .await?;
            let owner = organization.owner.clone();
            let draft = |expected, text: &str| -> Result<RoleDraft> {
                Ok(RoleDraft {
                    id: RoleId::new("support")?,
                    expected,
                    name: "Support".into(),
                    instructions: text.into(),
                })
            };
            roles
                .publish(
                    &organization,
                    &owner,
                    draft(None, "Answer support tickets.")?,
                    1,
                )
                .await?;
            let first = latest(&roles, &RoleId::new("support")?).await?;
            assert_eq!(first.revision.as_str(), "role2.1.support");
            let previous = LegacyRole::Executive.policy(PromptVersion::V3);
            let old_policy = previous.replacen(
                include_str!("../../../../packs/legacy/executive-session-v2.md"),
                "Answer support tickets.",
                1,
            );
            let original_pin = Revision::new("role.1.support")?;
            let old = session(original_pin.clone(), old_policy.clone())?;
            for swapped in [
                session(first.revision.clone(), old_policy.clone())?,
                session(original_pin.clone(), first.policy.clone())?,
            ] {
                assert!(for_binding(&roles, &swapped).await.is_err());
            }
            assert_eq!(for_binding(&roles, &old).await?.policy, old_policy);
            let drifted = session(
                original_pin,
                old_policy.replace("Answer support tickets.", "Send messages."),
            )?;
            assert!(for_binding(&roles, &drifted).await.is_err());
            let binding = session(first.revision.clone(), first.policy.clone())?;
            assert!(is_operator_binding(&roles, &binding).await?);

            roles
                .publish(
                    &organization,
                    &owner,
                    draft(Some(1), "Escalate billing.")?,
                    2,
                )
                .await?;
            assert_eq!(for_binding(&roles, &binding).await?, first);
            assert_eq!(for_binding(&roles, &old).await?.policy, old_policy);
            let second = latest(&roles, &RoleId::new("support")?).await?;
            assert_eq!(second.revision.as_str(), "role2.2.support");
            assert!(second.policy.starts_with("Escalate billing."));
            for forged in [
                session(second.revision.clone(), first.policy.clone())?,
                session(Revision::new("role.3.support")?, first.policy.clone())?,
                session(Revision::new("role.1.unknown")?, first.policy.clone())?,
            ] {
                assert!(!is_operator_binding(&roles, &forged).await?);
            }
            assert!(matches!(
                roles
                    .publish(&organization, &owner, draft(Some(1), "Stale edit.")?, 3)
                    .await,
                Err(Error::RevisionConflict)
            ));
            let member = PrincipalId::new("member")?;
            organization.set_member(
                &owner,
                member.clone(),
                Membership::Active {
                    project: policy.scope.project().clone(),
                    project_access: remorse::memory::Access::Write,
                    organization_access: remorse::memory::Access::Write,
                },
            )?;
            assert!(matches!(
                roles
                    .publish(&organization, &member, draft(Some(2), "Member edit.")?, 3)
                    .await,
                Err(Error::AccessDenied)
            ));
            drop(roles);
            sql.close().await?;
            Ok(())
        })
}

#[test]
fn legacy_policy_versions_keep_their_original_text() {
    assert_ne!(
        LegacyRole::Executive.policy(PromptVersion::V1),
        LegacyRole::Executive.policy(PromptVersion::V2)
    );
    assert!(
        LegacyRole::Executive
            .policy(PromptVersion::V1)
            .contains("This composition permits observation only")
    );
    assert!(
        LegacyRole::Executive
            .policy(PromptVersion::V2)
            .contains("accountable Chief of Staff")
    );
}
