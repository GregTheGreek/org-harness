use crate::Result;
use org_harness::{
    AccountId, ContextSnapshot, OrganizationId, PrincipalId, ProjectId, Revision, Scope,
    SessionBinding, SessionId, TaskId,
};

pub const SESSION: &str = "019b0000-0000-7000-8000-000000000001";
pub const PREFERENCE: &str = "Lead with the next action and use concise bullet points.";
pub const ACCOUNT: &str = "demo-crm";
pub const SOURCE: &str = r#"{"pages":[{"account":"demo-crm","binding_revision":"fixture-v1","requested_cursor":null,"observed_at_ms":0,"result":{"state":"available","records":[{"id":"lead-001","company":"Example Works","next_action":"Prepare a follow-up draft"}],"next":"page-2"}},{"account":"demo-crm","binding_revision":"fixture-v1","requested_cursor":"page-2","observed_at_ms":1,"result":{"state":"available","records":[{"id":"lead-002","company":"Sample Studio","next_action":"Confirm the requested meeting time"}],"next":null}}]}"#;

pub fn scope(principal: &str) -> Result<Scope> {
    Ok(Scope::new(
        OrganizationId::new("demo-org")?,
        PrincipalId::new(principal)?,
        ProjectId::new("demo-project")?,
    ))
}

pub fn binding() -> Result<SessionBinding> {
    Ok(SessionBinding::new(
        SessionId::new(SESSION)?,
        ContextSnapshot::new(
            scope("demo-user")?,
            TaskId::new("review-followups")?,
            AccountId::new(ACCOUNT)?,
            Revision::new("executive-v1")?,
            vec![PREFERENCE.to_owned()],
            include_str!("../../../packs/executive/operating.md").to_owned(),
        )?,
    ))
}
