use super::Policy;
use crate::Result;
use nanocode_durability_core::Sql;
use remorse::{Error, PrincipalId, records::RecordStore};
use remorse_team::api::host::{Context, FutureResult, HandHealth, Host, Snapshot};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    ops::{Deref, DerefMut},
    sync::Arc,
};

pub use remorse_team::api::token;

pub struct Team(remorse_team::Team);
impl Team {
    pub async fn open(
        sql: Arc<dyn Sql + Send + Sync>,
        policy: Policy,
        token: String,
    ) -> Result<Self> {
        let host = Native {
            crm: crate::crm::Config::load().await?,
            hands: BTreeMap::new(),
            hand_hosts: BTreeMap::new(),
        };
        Ok(Self(
            remorse_team::Team::with_host(sql, policy, token, Box::new(host)).await?,
        ))
    }
}
impl Deref for Team {
    type Target = remorse_team::Team;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl DerefMut for Team {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

struct Native {
    crm: Option<crate::crm::Config>,
    hands: BTreeMap<PrincipalId, super::hands::Attachment>,
    hand_hosts: BTreeMap<PrincipalId, super::hand_host::Host>,
}
impl Host for Native {
    fn recover<'a>(
        &'a mut self,
        store: &'a RecordStore,
        policy: &'a Policy,
    ) -> FutureResult<'a, ()> {
        Box::pin(crate::review::recover(store, policy.request_timeout_ms))
    }
    fn handle(&mut self, context: Context, operation: super::Operation) -> FutureResult<'_, Value> {
        use super::Operation;
        Box::pin(async move {
            match operation {
                Operation::Crm { command } => {
                    let config=self.crm.as_ref().ok_or("CRM is not configured. Select a reviewed account, procedure, memories and writer route on the host.")?;
                    let scope = context.scope.clone();
                    let service = config
                        .service(
                            context.sql.clone(),
                            context.policy.scope.clone(),
                            scope,
                            context.policy.workspace_bytes,
                        )
                        .await?
                        .ok_or(Error::AccessDenied)?;
                    let result = crate::crm::command(
                        &service,
                        &context.principal,
                        serde_json::from_value(command)?,
                    )
                    .await?;
                    Ok(result)
                }
                Operation::HandHostConnect {
                    endpoint,
                    credential,
                } => {
                    let host =
                        super::hand_host::Host::connect(endpoint, credential, &context.policy)
                            .await?;
                    let snapshot = host.snapshot();
                    self.hand_hosts.insert(context.principal.clone(), host);
                    Ok(snapshot)
                }
                Operation::HandHostForget { id } => {
                    self.hand_hosts
                        .get(&context.principal)
                        .ok_or(Error::NotFound)?
                        .check(&id)?;
                    self.hand_hosts.remove(&context.principal);
                    Ok(json!({"forgotten":true,"revoked":false}))
                }
                Operation::HandHostCommand { id, command } => {
                    use remorse_workbench::control::Command;
                    if matches!(command, Command::Issue { .. })
                        && self
                            .hands
                            .get(&context.principal)
                            .is_some_and(|hand| hand.active())
                    {
                        return Err(
                            "Disconnect the active local hand before issuing another grant.".into(),
                        );
                    }
                    let revoke = matches!(command, Command::Revoke { .. });
                    let host = self
                        .hand_hosts
                        .get_mut(&context.principal)
                        .ok_or(Error::NotFound)?;
                    let issued = host.execute(&id, command).await?;
                    let snapshot = host.snapshot();
                    if revoke
                        && let Some(hand) = self
                            .hands
                            .get(&context.principal)
                            .filter(|hand| hand.bound_to(host.binding()))
                    {
                        hand.stop().await;
                    }
                    if let Some((url, grant)) = issued {
                        let hand = super::hands::Attachment::start(
                            url,
                            grant,
                            &context.policy,
                            context.scope.clone(),
                            context.sql.clone(),
                        )
                        .await?;
                        self.hands.insert(context.principal.clone(), hand);
                    }
                    Ok(snapshot)
                }
                Operation::HandAttach { endpoint, grant } => {
                    if self
                        .hands
                        .get(&context.principal)
                        .is_some_and(|hand| hand.active())
                    {
                        return Err("A hand is already connecting or connected. Disconnect it explicitly before attaching another.".into());
                    }
                    let hand = super::hands::Attachment::start(
                        endpoint,
                        *grant,
                        &context.policy,
                        context.scope.clone(),
                        context.sql.clone(),
                    )
                    .await?;
                    let snapshot = hand.snapshot();
                    self.hands.insert(context.principal.clone(), hand);
                    Ok(snapshot)
                }
                Operation::HandDisconnect { id } => {
                    let hand = self.hands.get(&context.principal).ok_or(Error::NotFound)?;
                    hand.disconnect(&id).await?;
                    Ok(hand.snapshot())
                }
                _ => Err("Operation does not belong to the native records host".into()),
            }
        })
    }
    fn revoke<'a>(&'a mut self, principal: &'a PrincipalId) -> FutureResult<'a, ()> {
        Box::pin(async move {
            if let Some(hand) = self.hands.remove(principal) {
                hand.stop().await;
            }
            self.hand_hosts.remove(principal);
            Ok(())
        })
    }
    fn hand_health(&self, principal: &PrincipalId) -> HandHealth {
        self.hands
            .get(principal)
            .map_or(HandHealth::Detached, super::hands::Attachment::health)
    }
    fn snapshot(&self, principal: &PrincipalId) -> Snapshot {
        Snapshot {
            hand_host: self
                .hand_hosts
                .get(principal)
                .map(|host| host.snapshot())
                .unwrap_or(Value::Null),
            hand: self
                .hands
                .get(principal)
                .map(|hand| hand.snapshot())
                .unwrap_or(Value::Null),
        }
    }
}
