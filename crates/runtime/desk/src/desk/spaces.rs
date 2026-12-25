//! Shared spaces in the desk: members create a space, add colleagues and chat in
//! it. Messages are people talking to each other; posting one runs no model.
//! A message that mentions `@agent` asks the space's agent, which a host with a
//! model answers in the space's own session; its reply rides on that message.
//! The organization's existing space rules decide every operation.
use super::Policy;
use crate::Result;
use nanocode_durability_core::Sql;
use org_harness_runtime::{
    AccountId, Error, PrincipalId, RequestId, Scope, SessionRegistry, SpaceId,
    conversation::{ConversationLog, TurnState},
    organization::{Organization, OrganizationStore, SpaceRole},
    spaces::SpaceMessages,
};
use serde_json::{Value, json};
use std::sync::Arc;

/// The spaces a member belongs to, with their people, for the snapshot.
pub fn list(org: &Organization, principal: &PrincipalId) -> Value {
    let spaces: Vec<_> = org
        .member_spaces(principal)
        .into_iter()
        .filter_map(|(scope, space)| {
            let (id, _) = org.space_of(&scope)?;
            Some(json!({
                "id": id,
                "name": space.name,
                "goal": space.goal,
                "state": space.state,
                "owner": space.owner,
                "role": space.members.get(principal),
                "can_manage": &space.owner == principal || &org.owner == principal,
                "members": space.members.iter().map(|(principal, role)| json!({"principal":principal,"role":role})).collect::<Vec<_>>(),
            }))
        })
        .collect();
    json!(spaces)
}

/// A readable ID from the space's name, with a random suffix so two spaces with
/// the same name never collide.
fn new_id(name: &str) -> Result<SpaceId> {
    let mut slug = String::new();
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
        if slug.len() >= 24 {
            break;
        }
    }
    let slug = slug.trim_end_matches('-');
    let suffix = &nanocode_platform::uuid_v4().simple().to_string()[..6];
    Ok(SpaceId::new(if slug.is_empty() {
        format!("space-{suffix}")
    } else {
        format!("{slug}-{suffix}")
    })?)
}

pub async fn create(
    directory: &OrganizationStore,
    mut org: Organization,
    principal: &PrincipalId,
    name: String,
    goal: String,
) -> Result<Value> {
    let id = new_id(&name)?;
    let account = AccountId::new(format!("space-{}", id.as_str()))?;
    org.create_space(
        principal,
        id.clone(),
        name.trim().into(),
        goal.trim().into(),
        account,
    )?;
    let saved = directory.save(&org).await?;
    Ok(json!({"id":id,"revision":saved.revision}))
}

pub async fn member(
    directory: &OrganizationStore,
    mut org: Organization,
    principal: &PrincipalId,
    space: SpaceId,
    target: PrincipalId,
    role: Option<SpaceRole>,
) -> Result<Value> {
    org.set_space_member(principal, &space, target, role)
        .map_err(refused)?;
    let saved = directory.save(&org).await?;
    Ok(json!({"ok":true,"revision":saved.revision}))
}

pub async fn messages(
    sql: Arc<dyn Sql + Send + Sync>,
    policy: &Policy,
    org: &Organization,
    principal: &PrincipalId,
    space: &SpaceId,
    after: Option<u64>,
) -> Result<Value> {
    let scope = Scope::space(org.organization.clone(), space);
    let page = SpaceMessages::open(sql.clone())
        .await?
        .page(
            org,
            &scope,
            principal,
            after.unwrap_or(0),
            policy.memory_page_items,
            policy.request_bytes,
        )
        .await
        .map_err(refused)?;
    let replies = replies(sql, policy, &scope).await?;
    let mut value = serde_json::to_value(&page)?;
    for (message, item) in page.messages.iter().zip(
        value["messages"]
            .as_array_mut()
            .ok_or(Error::InvalidRecord)?,
    ) {
        if message.mention {
            item["reply"] = match replies.get(&message.request) {
                Some(TurnState::Running { stage, partial, .. }) => {
                    json!({"status":"running","stage":stage,"partial":partial})
                }
                Some(state) => serde_json::to_value(state)?,
                // No host with a model took the mention: none is connected,
                // the agent was busy, or the host runs no agent in spaces.
                None => json!({"status":"unavailable"}),
            };
        }
    }
    Ok(value)
}

/// The agent's turns in a space's sessions, by the request of the message that
/// asked for each.
async fn replies(
    sql: Arc<dyn Sql + Send + Sync>,
    policy: &Policy,
    scope: &Scope,
) -> Result<std::collections::BTreeMap<RequestId, TurnState>> {
    let registry = SessionRegistry::open(sql.clone()).await?;
    let mut replies = std::collections::BTreeMap::new();
    for session in registry.sessions(scope, policy.workspace_bytes).await? {
        let binding = registry.load(scope, &session).await?;
        let log = ConversationLog::open(sql.clone(), binding, policy.workspace_bytes).await?;
        for turn in log.load().await?.turns {
            replies.insert(turn.request, turn.state);
        }
    }
    Ok(replies)
}

#[allow(clippy::too_many_arguments)]
pub async fn send(
    sql: Arc<dyn Sql + Send + Sync>,
    policy: &Policy,
    org: &Organization,
    principal: &PrincipalId,
    space: &SpaceId,
    request: RequestId,
    text: String,
    after: Option<u64>,
) -> Result<Value> {
    let message = SpaceMessages::open(sql)
        .await?
        .post(
            org,
            &Scope::space(org.organization.clone(), space),
            request,
            principal.clone(),
            text,
            after,
            super::now()?,
            policy.request_bytes,
        )
        .await
        .map_err(refused)?;
    Ok(serde_json::to_value(message)?)
}

/// A refusal inside a space is not lost sign-in: hosts answer `AccessDenied`
/// as expired access. It also does not say whether the space exists.
fn refused(error: Error) -> Error {
    match error {
        Error::AccessDenied | Error::NotFound => {
            Error::InvalidInput("no such space, or you cannot do that in it; ask its owner".into())
        }
        error => error,
    }
}
