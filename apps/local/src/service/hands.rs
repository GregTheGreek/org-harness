use super::Policy;
use crate::{
    Result,
    hand_attach::{self, Control, Grant, Phase},
};
use nanocode_durability_core::Sql;
use nanocode_tool_host::embedded::HostFuture;
use remorse::{
    Error, Scope, SessionBinding, organization::OrganizationStore, prompt::TurnAuthorization,
};
use serde_json::{Value, json};
use std::sync::Arc;

pub struct Attachment {
    id: String,
    endpoint: String,
    binding: SessionBinding,
    workbench: remorse_workbench::Limits,
    expires_at_ms: u64,
    control: Arc<Control>,
}

struct Authority {
    directory: OrganizationStore,
    scope: Scope,
}
impl TurnAuthorization for Authority {
    fn check<'a>(
        &'a self,
        _: &'a SessionBinding,
    ) -> HostFuture<'a, std::result::Result<(), Error>> {
        Box::pin(async move {
            let org = self.directory.load().await?;
            if org.access(self.scope.principal())?.scope() != &self.scope {
                return Err(Error::AccessDenied);
            }
            Ok(())
        })
    }
}

impl Attachment {
    pub async fn start(
        url: String,
        grant: Grant,
        policy: &Policy,
        scope: Scope,
        sql: Arc<dyn Sql + Send + Sync>,
    ) -> Result<Self> {
        hand_attach::validate(&url, &grant)?;
        limits(policy, grant.workbench)?;
        let authority = Arc::new(Authority {
            directory: OrganizationStore::open(sql, policy.scope.clone(), policy.workspace_bytes)
                .await?,
            scope,
        });
        let control = Arc::new(Control::new());
        let this = Self {
            id: nanocode_platform::uuid_v4().to_string(),
            endpoint: url.clone(),
            binding: grant.binding.clone(),
            workbench: grant.workbench,
            expires_at_ms: grant.expires_at_ms,
            control: control.clone(),
        };
        let socket_policy =
            crate::run::policy(policy.request_timeout_ms.get(), policy.request_bytes.get())?;
        nanocode_executor::spawn(async move {
            let result =
                hand_attach::connect(&url, grant, socket_policy, Some(authority), control.clone())
                    .await;
            let reason = if control.stop.is_fired() {
                "Disconnected locally. Reconcile any in-flight work before requesting a new grant."
            } else if nanocode_platform::unix_millis() >= this.expires_at_ms {
                "Grant expired. Request a new grant; no work was replayed."
            } else if result.is_err() {
                "Connection failed or closed. Check endpoint, one-use grant and host catalog acceptance. Reconcile in-flight work before reconnecting."
            } else {
                "Connection ended. No work was replayed."
            };
            control.phase.set(Phase::Stopped { reason });
            control.done.fire();
        });
        Ok(this)
    }

    pub fn bound_to(&self, binding: &SessionBinding) -> bool {
        &self.binding == binding
    }

    pub fn health(&self) -> remorse_team::api::host::HandHealth {
        use remorse_team::api::host::{AttachmentHealth, HandHealth};
        HandHealth::Attachment(Box::new(AttachmentHealth {
            id: self.id.clone(),
            session: self.binding.session().clone(),
            account: self.binding.context().read_account().clone(),
            catalog: self.binding.context().catalog().cloned(),
            expires_at_ms: self.expires_at_ms,
            workbench: self.workbench,
            connection: self.control.phase.read(Clone::clone),
        }))
    }

    pub fn snapshot(&self) -> Value {
        json!({"id":self.id,"endpoint":self.endpoint,"binding":self.binding,"workbench":self.workbench,"expires_at_ms":self.expires_at_ms,"connection":&*self.control.phase.get()})
    }

    pub fn active(&self) -> bool {
        !self.control.done.is_fired()
    }

    pub async fn disconnect(&self, id: &str) -> Result<()> {
        if id != self.id {
            return Err(Error::RevisionConflict.into());
        }
        self.stop().await;
        Ok(())
    }

    pub async fn stop(&self) {
        self.control.stop.fire();
        self.control.done.wait().await;
    }
}
impl Drop for Attachment {
    fn drop(&mut self) {
        self.control.stop.fire();
    }
}

pub fn limits(policy: &Policy, offered: remorse_workbench::Limits) -> Result<()> {
    remorse_workbench::definition(offered)?;
    let offered = serde_json::to_value(offered)?;
    let ceiling = serde_json::to_value(policy.workbench_limits()?)?;
    for (name, value) in offered.as_object().ok_or("invalid workbench limits")? {
        if value.as_u64().ok_or("invalid workbench limit")?
            > ceiling[name].as_u64().ok_or("invalid workbench limit")?
        {
            return Err(format!("hand grant exceeds workbench {name}; request a smaller grant or explicitly change the server policy").into());
        }
    }
    Ok(())
}
