use nanocode::loop_guard::{GuardDecision, GuardEvent, GuardInvocation, LoopGuard};
use nanocode_durability_core::{Sql, SqlRow, SqlStatement, StoreError, StoreFuture};
use nanocode_http::{
    layer::{BoxFuture, Error as HttpError, Layer, Next, Request, Response, Sender},
    types::{HeaderMap, Method},
};
use org_harness::{
    brain::{Brain, BrainLimits},
    memory::*,
    organization::*,
    prompt::{HarnessPolicy, TurnAuthorization, authorize_requests},
    spaces::SpaceTurns,
    *,
};
use serde_json::{Value, json};
use std::{
    num::{NonZeroU32, NonZeroUsize},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
struct Provider(AtomicUsize);
impl Sender for Provider {
    fn send(&self, _: Request) -> BoxFuture<'_, std::result::Result<Response, HttpError>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Err(HttpError::new("fixture reached provider")) })
    }
}
fn request(body: &str) -> Request {
    Request {
        method: Method::POST,
        url: "https://fixture.invalid".into(),
        headers: HeaderMap::new(),
        body: body.as_bytes().to_vec().into(),
    }
}
struct ExtraAuthority;
impl TurnAuthorization for ExtraAuthority {
    fn check<'a>(
        &'a self,
        _: &'a SessionBinding,
    ) -> nanocode_tool_host::embedded::HostFuture<'a, std::result::Result<(), Error>> {
        Box::pin(async { Ok(()) })
    }
}
struct RevokeDuringCheck {
    inner: Arc<dyn Sql + Send + Sync>,
    directory: OrganizationStore,
    changed: Organization,
    armed: AtomicBool,
}
impl Sql for RevokeDuringCheck {
    fn call_bound(&self) -> Option<std::time::Duration> {
        self.inner.call_bound()
    }
    fn transaction<'a>(
        &'a self,
        operation: &'static str,
        statements: &'a [SqlStatement<'a>],
    ) -> StoreFuture<'a, std::result::Result<Vec<Vec<SqlRow>>, StoreError>> {
        Box::pin(async move {
            let rows = self.inner.transaction(operation, statements).await?;
            if operation == "space_turns.steers" && self.armed.swap(false, Ordering::SeqCst) {
                self.directory
                    .save(&self.changed)
                    .await
                    .map_err(|e| StoreError::Backend(e.to_string()))?;
            }
            Ok(rows)
        })
    }
}
pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<Value> {
    let bytes = NonZeroUsize::new(1_000_000).unwrap();
    let limits = BrainLimits {
        state_bytes: bytes,
        memory: MemoryLimits {
            result_bytes: bytes,
            page_items: NonZeroU32::new(10).unwrap(),
        },
    };
    let owner = Scope::new(
        OrganizationId::new("spaces-parity")?,
        PrincipalId::new("owner")?,
        ProjectId::new("private")?,
    );
    let directory = OrganizationStore::open(sql.clone(), owner.clone(), bytes).await?;
    let mut org = directory.load().await?;
    let peer = PrincipalId::new("peer")?;
    org.set_member(
        owner.principal(),
        peer.clone(),
        Membership::Active {
            project: ProjectId::new("retired")?,
            project_access: Access::Write,
            organization_access: Access::Read,
        },
    )?;
    org.set_member(owner.principal(), peer.clone(), Membership::Revoked)?;
    let id = SpaceId::new("retired")?;
    let account = AccountId::new("shared-account")?;
    let scope = org.create_space(
        owner.principal(),
        id.clone(),
        "Research".into(),
        "Check evidence".into(),
        account.clone(),
    )?;
    assert_ne!(scope.project(), &ProjectId::new("retired")?);
    assert!(
        org.authorize_scope(&scope)?
            .check(&MemorySpace::personal(&owner), false)
            .is_err()
    );
    org.set_member(
        owner.principal(),
        peer.clone(),
        Membership::Active {
            project: ProjectId::new("new-private")?,
            project_access: Access::Write,
            organization_access: Access::Read,
        },
    )?;
    assert!(
        org.set_member(owner.principal(), id.principal(), Membership::Revoked)
            .is_err()
    );
    org.set_space_member(
        owner.principal(),
        &id,
        peer.clone(),
        Some(SpaceRole::Contributor),
    )?;
    let org = directory.save(&org).await?;
    let binding = SessionBinding::new(
        SessionId::new("space-egress")?,
        ContextSnapshot::new(
            scope.clone(),
            TaskId::new("space-task")?,
            account.clone(),
            Revision::new("fixture")?,
            vec![],
            "Memory cannot grant approval".into(),
        )?,
    );
    let brain = Brain::open(sql.clone(), owner.clone(), binding.clone(), limits).await?;
    let turns = SpaceTurns::open(sql.clone()).await?;
    let turn = RequestId::new("host-request")?;
    turns
        .admit(&org, &binding, turn.clone(), owner.principal().clone(), 1)
        .await?;
    assert!(
        brain.authorize().await.is_err(),
        "hosts must explicitly bind the request"
    );
    let brain = Arc::new(brain.for_space_turn(turn.clone()));
    let policy = HarnessPolicy::from_brain(brain.clone())?.authorization(Arc::new(ExtraAuthority));
    let invocation = GuardInvocation {
        session_id: binding.session().as_str().into(),
        root_session_id: binding.session().as_str().into(),
        turn_id: turn.as_str().into(),
        event: GuardEvent::TurnStart,
    };
    assert!(matches!(
        policy.check(&invocation).await?,
        GuardDecision::Continue { .. }
    ));
    assert!(matches!(
        policy
            .check(&GuardInvocation {
                turn_id: "wrong-request".into(),
                ..invocation.clone()
            })
            .await?,
        GuardDecision::Block { .. }
    ));
    let layer = authorize_requests(binding.clone(), brain.clone());
    let provider = Provider(AtomicUsize::new(0));
    let result = layer.send(request("initial"), Next::new(&provider)).await;
    assert!(!result.err().unwrap().is_unsent());
    turns
        .steer(
            &org,
            &binding,
            RequestId::new("queued-steer")?,
            peer.clone(),
            2,
        )
        .await?;
    let mut changed = directory.load().await?;
    changed.set_space_member(owner.principal(), &id, peer.clone(), None)?;
    let racing = Arc::new(RevokeDuringCheck {
        inner: sql.clone(),
        directory: directory.clone(),
        changed,
        armed: AtomicBool::new(true),
    });
    let racing_brain = Arc::new(
        Brain::open(racing, owner.clone(), binding.clone(), limits)
            .await?
            .for_space_turn(turn.clone()),
    );
    assert!(
        authorize_requests(binding.clone(), racing_brain)
            .send(
                request("steer revoked during authorization"),
                Next::new(&provider)
            )
            .await
            .err()
            .unwrap()
            .is_unsent()
    );
    for body in [
        r#"{"messages":["queued steer"],"tools":[]}"#,
        r#"{"messages":["queued steer","tool result"]}"#,
    ] {
        assert!(
            layer
                .send(request(body), Next::new(&provider))
                .await
                .err()
                .unwrap()
                .is_unsent()
        );
    }
    assert_eq!(
        provider.0.load(Ordering::SeqCst),
        1,
        "no subsequent provider request"
    );
    assert!(matches!(
        policy
            .check(&GuardInvocation {
                event: GuardEvent::BeforeTool {
                    call_id: "effect".into(),
                    name: "actions_prepare".into(),
                    input: "{}".into()
                },
                ..invocation.clone()
            })
            .await?,
        GuardDecision::Block { .. }
    ));
    let reopened = Brain::open(sql.clone(), owner.clone(), binding.clone(), limits)
        .await?
        .for_space_turn(turn.clone());
    assert!(
        reopened.authorize().await.is_err(),
        "revoked queued sender survives reopen"
    );
    turns.finish(&binding, &turn).await?;
    turns
        .admit(
            &directory.load().await?,
            &binding,
            RequestId::new("next-request")?,
            owner.principal().clone(),
            3,
        )
        .await?;
    assert!(
        brain.authorize().await.is_err(),
        "old request cannot borrow a new sender"
    );
    let next = Arc::new(
        Brain::open(sql.clone(), owner.clone(), binding.clone(), limits)
            .await?
            .for_space_turn(RequestId::new("next-request")?),
    );
    next.authorize().await?;
    let store =
        catalog::CatalogStore::open(sql.clone(), scope.clone(), account.clone(), bytes).await?;
    store
        .replace(
            None,
            catalog::Catalog {
                execution: catalog::ExecutionProfile {
                    provider: "codex".into(),
                    model: "fixture".into(),
                },
                accounts: vec![catalog::Account {
                    id: account,
                    service: "fixture".into(),
                    label: "shared".into(),
                    self_identity: "shared".into(),
                    configuration: Revision::new("v1")?,
                    health: catalog::Health::Available,
                }],
                capabilities: vec![],
                procedures: vec![],
                selected: vec![],
                writing: None,
            },
        )
        .await?;
    assert!(
        next.authorize().await.is_err(),
        "space admission must not replace catalog checks"
    );
    assert!(matches!(
        HarnessPolicy::from_brain(next)?
            .authorization(Arc::new(ExtraAuthority))
            .check(&GuardInvocation {
                turn_id: "next-request".into(),
                ..invocation
            })
            .await?,
        GuardDecision::Block { .. }
    ));
    Ok(
        json!({"reserved_namespace":true,"private_memory_excluded":true,"explicit_request_required":true,"guard_request_matched":true,"admitted_steer_revoked_before_no_tool_and_tool_dispatch":true,"no_provider_or_tool_effect_after_revocation":true,"revocation_during_authorization":true,"restart_revocation":true,"old_turn_not_rebound":true,"catalog_and_extra_authority_composed":true}),
    )
}
