use nanocode_durability_core::Sql;
use org_harness::{memory::Access, organization::*, roles::*, *};
use serde_json::{Value, json};
use std::{num::NonZeroUsize, sync::Arc};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub async fn verify(sql: Arc<dyn Sql + Send + Sync>) -> Result<Value> {
    let scope = Scope::new(
        OrganizationId::new("role-contract")?,
        PrincipalId::new("owner")?,
        ProjectId::new("project")?,
    );
    let bytes = NonZeroUsize::new(65_536).unwrap();
    let owner = scope.principal();
    let peer = PrincipalId::new("peer")?;
    let mut org = Organization::new(&scope);
    org.set_member(
        owner,
        peer.clone(),
        Membership::Active {
            project: scope.project().clone(),
            project_access: Access::Read,
            organization_access: Access::Read,
        },
    )?;
    let store = RoleStore::open(sql.clone(), scope.organization().clone(), bytes).await?;
    let draft = RoleDraft {
        id: RoleId::new("research")?,
        expected: None,
        name: "Research".into(),
        instructions: "Cite inspected sources; drafts need approval.".into(),
    };
    assert!(matches!(
        store.publish(&org, &peer, draft.clone(), 1).await,
        Err(Error::AccessDenied)
    ));
    assert!(store.publish(&org, owner, draft.clone(), -1).await.is_err());
    let first = store.publish(&org, owner, draft.clone(), 1).await?;
    assert_eq!(parse_pin(&first.pin()?), Some((draft.id.clone(), 1)));
    assert!(matches!(
        store.publish(&org, owner, draft.clone(), 2).await,
        Err(Error::RevisionConflict)
    ));
    let second = store
        .publish(
            &org,
            owner,
            RoleDraft {
                expected: Some(1),
                instructions: "Prefer primary sources; drafts still need approval.".into(),
                ..draft.clone()
            },
            2,
        )
        .await?;
    assert_eq!(second.revision, 2);
    assert_eq!(store.read(&draft.id, Some(1)).await?, first);
    assert_eq!(store.read(&draft.id, None).await?, second);
    assert_eq!(store.list().await?, vec![second.clone()]);
    for expected in [0, i64::MAX as u64, u64::MAX] {
        assert!(
            store
                .publish(
                    &org,
                    owner,
                    RoleDraft {
                        expected: Some(expected),
                        ..draft.clone()
                    },
                    3
                )
                .await
                .is_err()
        );
    }
    assert_eq!(store.read(&draft.id, None).await?, second);
    let reopened = RoleStore::open(sql.clone(), scope.organization().clone(), bytes).await?;
    assert_eq!(reopened.read(&draft.id, Some(1)).await?, first);
    let other = RoleStore::open(sql.clone(), OrganizationId::new("other-role-org")?, bytes).await?;
    assert!(other.list().await?.is_empty());
    assert!(matches!(
        other.read(&draft.id, None).await,
        Err(Error::NotFound)
    ));
    assert!(matches!(
        other.publish(&org, owner, draft.clone(), 3).await,
        Err(Error::AccessDenied)
    ));
    let bounded = RoleStore::open(
        sql.clone(),
        scope.organization().clone(),
        NonZeroUsize::new(1).unwrap(),
    )
    .await?;
    assert!(matches!(
        bounded.read(&draft.id, None).await,
        Err(Error::BudgetExceeded { .. })
    ));
    assert!(matches!(
        bounded.list().await,
        Err(Error::BudgetExceeded { .. })
    ));
    assert!(matches!(
        bounded
            .publish(
                &org,
                owner,
                RoleDraft {
                    expected: Some(2),
                    ..draft
                },
                3
            )
            .await,
        Err(Error::BudgetExceeded { .. })
    ));
    assert_eq!(store.read(&first.id, None).await?, second);
    Ok(
        json!({"owner_only":true,"immutable_revision":true,"stale_write_rejected":true,"exact_pin":true,"restart":true,"organization_isolation":true,"sql_integer_range":true,"read_write_budgets":true}),
    )
}
