pub mod transfer;
use crate::Limits;
use nanocode_code_mode::remote::{RemoteCatalog, RemoteContext, RemoteFrame, RemoteOperation};
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
use org_harness::{Error, SessionBinding};
use org_harness_workbench::{Limits as WorkbenchLimits, control, development};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    ControlAuthorization {
        identity: control::Identity,
    },
    Control {
        identity: control::Identity,
        policy: control::Policy,
        command: control::Command,
    },
    Bind {
        binding: Box<SessionBinding>,
    },
    Issue {
        expires_at_ms: u64,
        workbench: WorkbenchLimits,
        #[serde(default)]
        development: Option<development::Limits>,
    },
    Redeem {
        token: String,
    },
    Authorization {},
    Revoke {},
    Offer {
        connection: String,
        catalog: String,
    },
    Check {
        connection: String,
    },
    Configuration {
        connection: String,
        provider: String,
    },
    Send {
        connection: String,
        frames: Vec<String>,
    },
    Receive {
        connection: String,
        frames: Vec<String>,
    },
    Close {
        connection: String,
    },
}

#[derive(Serialize, Deserialize)]
struct State {
    #[serde(default)]
    revision: u64,
    binding: SessionBinding,
    attachment: Attachment,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case")]
enum Attachment {
    Closed,
    Issued {
        token_hash: String,
        lease: Lease,
    },
    Connected {
        connection: String,
        lease: Lease,
    },
    Ready {
        connection: String,
        lease: Lease,
        catalog: String,
    },
}

#[derive(Serialize, Deserialize)]
struct Lease {
    expires_at_ms: u64,
    workbench: WorkbenchLimits,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    development: Option<development::Limits>,
}

impl Lease {
    /// Returns the exact tool catalog this lease installs, in hand order.
    fn tools(&self) -> Result<Vec<nanocode_tool_host::ToolDefinition>, Error> {
        let mut tools = vec![org_harness_workbench::definition(self.workbench)?];
        if let Some(limits) = &self.development {
            tools.extend(development::definitions(limits)?);
        }
        Ok(tools)
    }
    fn names(&self) -> Result<Vec<String>, Error> {
        Ok(self
            .tools()?
            .iter()
            .map(|tool| tool.name().to_owned())
            .collect())
    }
}

impl Attachment {
    fn lease(&self) -> Option<&Lease> {
        match self {
            Self::Closed => None,
            Self::Issued { lease, .. }
            | Self::Connected { lease, .. }
            | Self::Ready { lease, .. } => Some(lease),
        }
    }
    fn check(&self, expected: &str) -> Result<&Lease, Error> {
        let (connection, lease) = match self {
            Self::Connected { connection, lease }
            | Self::Ready {
                connection, lease, ..
            } => (connection, lease),
            _ => return Err(Error::AccessDenied),
        };
        if connection != expected || nanocode_platform::unix_millis() >= lease.expires_at_ms {
            return Err(Error::AccessDenied);
        }
        Ok(lease)
    }
}

pub async fn execute(
    sql: Arc<dyn Sql + Send + Sync>,
    limits: Limits,
    command: Command,
) -> Result<Value, Error> {
    sql.run(SqlAccess::Schema, "hand.schema", &[SqlStatement {
        sql: "CREATE TABLE IF NOT EXISTS org_hand_host (id INTEGER PRIMARY KEY CHECK(id = 1), state TEXT NOT NULL)", params: vec![],
    }]).await?;
    if let Command::Bind { binding } = command {
        binding.authorize(binding.context().scope())?;
        let encoded = serde_json::to_string(&State {
            revision: 0,
            binding: *binding.clone(),
            attachment: Attachment::Closed,
        })?;
        budget(encoded.len(), limits.state_bytes.get())?;
        sql.transaction("hand.bind", &[SqlStatement {
            sql: "INSERT INTO org_hand_host (id,state) VALUES (1,$1) ON CONFLICT(id) DO NOTHING", params: vec![&encoded],
        }]).await?;
        if load(&*sql).await?.0.binding != *binding {
            return Err(Error::BindingConflict);
        }
        return Ok(json!({"bound":true}));
    }
    let (mut state, previous) = load(&*sql).await?;
    let (command, reviewed_policy) = match command {
        Command::ControlAuthorization { identity } => {
            control_identity(&state, &identity)?;
            let mut request = authorization(&state.binding);
            request["command"]["op"] = json!("hand_manage");
            return Ok(request);
        }
        Command::Control {
            identity,
            policy,
            command,
        } => {
            control_identity(&state, &identity)?;
            org_harness_workbench::definition(policy.workbench)?;
            if let Some(limits) = &policy.development {
                development::definitions(limits)?;
            }
            let current = control_view(&state, policy.clone())?;
            let command = match command {
                control::Command::Inspect {} => return Ok(json!({"view":current,"grant":null})),
                control::Command::Issue {
                    review,
                    expires_at_ms,
                } => {
                    if review != current.review {
                        return Err(Error::RevisionConflict);
                    }
                    control::provider(&policy.provider)?;
                    let last = nanocode_platform::unix_millis()
                        .checked_add(policy.max_lease_ms.get())
                        .ok_or_else(|| Error::InvalidInput("lease duration overflow".into()))?;
                    if expires_at_ms > last {
                        return Err(Error::InvalidInput(
                            "lease exceeds host duration policy".into(),
                        ));
                    }
                    Command::Issue {
                        expires_at_ms,
                        workbench: policy.workbench,
                        development: policy.development.clone(),
                    }
                }
                control::Command::Revoke { review } => {
                    if review != current.review {
                        return Err(Error::RevisionConflict);
                    }
                    Command::Revoke {}
                }
            };
            (command, Some(policy))
        }
        command => (command, None),
    };
    let issued = matches!(command, Command::Issue { .. });
    let result = match command {
        Command::Bind { .. } | Command::Control { .. } | Command::ControlAuthorization { .. } => {
            unreachable!()
        }
        Command::Authorization {} => return Ok(authorization(&state.binding)),
        Command::Revoke {} => {
            advance(&mut state)?;
            state.attachment = Attachment::Closed;
            json!({"closed":true})
        }
        Command::Issue {
            expires_at_ms,
            workbench,
            development,
        } => {
            let now = nanocode_platform::unix_millis();
            if expires_at_ms <= now
                || expires_at_ms > i64::MAX as u64
                || state
                    .attachment
                    .lease()
                    .is_some_and(|lease| lease.expires_at_ms > now)
            {
                return Err(Error::InvalidInput(
                    "close the current attachment before issuing a future-dated lease".into(),
                ));
            }
            let lease = Lease {
                expires_at_ms,
                workbench,
                development,
            };
            lease.tools()?;
            advance(&mut state)?;
            let token = format!(
                "{}{}",
                nanocode_platform::uuid_v4().simple(),
                nanocode_platform::uuid_v4().simple()
            );
            let mut grant = json!({"token":token,"binding":hand_binding(&state.binding),"workbench":workbench,"expires_at_ms":expires_at_ms});
            if let Some(limits) = &lease.development {
                grant["development"] = json!(limits);
            }
            state.attachment = Attachment::Issued {
                token_hash: digest(&token),
                lease,
            };
            grant
        }
        Command::Redeem { token } => {
            let Attachment::Issued { token_hash, lease } = state.attachment else {
                return Err(Error::AccessDenied);
            };
            if digest(&token) != token_hash
                || nanocode_platform::unix_millis() >= lease.expires_at_ms
            {
                return Err(Error::AccessDenied);
            }
            let connection = nanocode_platform::uuid_v4().to_string();
            state.attachment = Attachment::Connected {
                connection: connection.clone(),
                lease,
            };
            json!({"connection":connection,"authorization":authorization(&state.binding)})
        }
        Command::Offer {
            connection,
            catalog,
        } => {
            state.attachment.check(&connection)?;
            let Attachment::Connected { lease, .. } = state.attachment else {
                return Err(Error::AccessDenied);
            };
            let catalog = catalog_frame(&catalog, &lease, limits.state_bytes.get())?;
            state.attachment = Attachment::Ready {
                connection,
                lease,
                catalog: catalog.clone(),
            };
            json!({"catalog":catalog})
        }
        Command::Check { connection } => {
            let lease = state.attachment.check(&connection)?;
            return Ok(
                json!({"authorization":authorization(&state.binding),"expires_at_ms":lease.expires_at_ms}),
            );
        }
        Command::Configuration {
            connection,
            provider,
        } => {
            control::provider(&provider)?;
            if !matches!(state.attachment, Attachment::Ready { .. }) {
                return Err(Error::AccessDenied);
            }
            let lease = state.attachment.check(&connection)?;
            let tools: Vec<Value> = lease.tools()?.iter().map(|tool| json!({
                "name":tool.name(),"description":tool.description(),"parameters":tool.parameters(),"effect":"external"
            })).collect();
            let names = lease.names()?;
            let mut instructions = "An authenticated offline workbench is attached. Invoke it inside Code Mode with tools.workbench_run({hand: \"workbench\", script, files, outputs}). It is a tools-only hand, not a JavaScript execution host. Direct host invocation is not supported. Pass exact artifact revisions in files and use save for a private output receipt, or verify inline output before using artifacts_write. This attachment grants no access to host files, network, other sessions, shared-memory publication, action approval or task acceptance.".to_owned();
            if lease.development.is_some() {
                instructions.push_str(" This `workbench` hand is the organization's remote development machine (a boxd Linux VM with git, the code repository and a build toolchain); when someone asks for the dev machine, boxd or a shell, they mean it. When you report shell work, say it ran on the boxd development machine and give the full paths, such as /home/agent/work/REPO, and claim only what a command result showed. Run every check yourself and never ask a person to run commands, run the app locally or send screenshots: check visual work on the machine, such as with scripts/check-ui, which renders apps/ui in Playwright and saves screenshots under output/ui-test/screens. Commit without asking: the machine has no git identity of its own, so commit with git -c user.name='Remorse agent' -c user.email=agent@remorse.invalid commit; github_push remakes each commit as the GitHub App's bot with the person who asked as co-author, so that identity never reaches GitHub. If the workbench connection drops, say so plainly: the host reconnects the machine at the next message. Invoke tools.dev_exec_command({hand: \"workbench\", cmd, workdir}) and continue long commands with dev_write_stdin, dev_list_sessions and dev_terminate_session. Commands run as an unprivileged user under the granted root and stop when the lease ends. A running shell is not approval to publish, deploy or act externally.");
            }
            return Ok(
                json!({"authorization":authorization(&state.binding),"tools":tools,"instructions":instructions,"configuration":{
                    "provider":provider,"hands":true,"code_mode":true,"host_cells":true,"claude_orchestration":"code_mode","codex_orchestration":"code_mode","attached_hands":[{"connection":connection,"hand":"workbench"}],
                    "hand_tools":{"claude":{"include":names},"codex":{"include":names}}
                }}),
            );
        }
        Command::Send { connection, frames } => {
            let lease = state.attachment.check(&connection)?;
            if !matches!(state.attachment, Attachment::Ready { .. }) {
                return Err(Error::AccessDenied);
            }
            let mut stages = vec![];
            let mut sent = vec![];
            for (index, text) in frames.into_iter().enumerate() {
                let frame = outgoing(&state.binding, lease, &text, limits.state_bytes.get())?;
                if let RemoteFrame::Request {
                    id,
                    operation: RemoteOperation::Call { name, input, .. },
                    ..
                } = &frame
                    && name == "workbench_run"
                    && org_harness_workbench::artifacts::requested(input)
                {
                    stages.push(json!({"index":index,"key":id.to_string(),"route":transfer::route(&state,lease)}));
                }
                sent.push(frame.encode(limits.state_bytes.get()).map_err(wire_error)?);
            }
            return Ok(json!({"frames":sent,"stages":stages}));
        }
        Command::Receive { connection, frames } => {
            state.attachment.check(&connection)?;
            if !matches!(state.attachment, Attachment::Ready { .. }) {
                return Err(Error::AccessDenied);
            }
            let mut replies = vec![];
            for (index, frame) in frames.iter().enumerate() {
                let frame =
                    RemoteFrame::decode(frame, limits.result_bytes.get()).map_err(wire_error)?;
                match frame {
                    RemoteFrame::Reply { id, .. } => {
                        replies.push(json!({"index":index,"key":id.to_string()}))
                    }
                    RemoteFrame::Ack { .. } => {}
                    _ => return Err(Error::AccessDenied),
                }
            }
            return Ok(json!({"frames":frames,"replies":replies}));
        }
        Command::Close { connection } => {
            match &state.attachment {
                Attachment::Connected {
                    connection: current,
                    ..
                }
                | Attachment::Ready {
                    connection: current,
                    ..
                } if current == &connection => {}
                _ => return Err(Error::AccessDenied),
            }
            state.attachment = Attachment::Closed;
            json!({"closed":true})
        }
    };
    let encoded = serde_json::to_string(&state)?;
    budget(encoded.len(), limits.state_bytes.get())?;
    sql.transaction(
        "hand.transition",
        &[SqlStatement {
            sql: "UPDATE org_hand_host SET state = $1 WHERE id = 1 AND state = $2",
            params: vec![&encoded, &previous],
        }],
    )
    .await?;
    if load(&*sql).await?.1 != encoded {
        return Err(Error::RevisionConflict);
    }
    if let Some(policy) = reviewed_policy {
        return Ok(
            json!({"view":control_view(&state, policy)?,"grant":if issued { result } else { Value::Null }}),
        );
    }
    Ok(result)
}

fn advance(state: &mut State) -> Result<(), Error> {
    state.revision = state
        .revision
        .checked_add(1)
        .ok_or_else(|| Error::InvalidInput("hand revision overflow".into()))?;
    Ok(())
}

fn control_identity(state: &State, identity: &control::Identity) -> Result<(), Error> {
    state.binding.authorize(&identity.scope)?;
    state.binding.check_call(identity.session.as_str())
}

fn hand_binding(binding: &SessionBinding) -> SessionBinding {
    SessionBinding::new(binding.session().clone(), binding.context().clone())
}

fn control_view(state: &State, policy: control::Policy) -> Result<control::View, Error> {
    let review = digest(&serde_json::to_string(&(
        &state.binding,
        state.revision,
        &policy,
    ))?);
    let lease = match &state.attachment {
        Attachment::Closed => control::Lease::Closed,
        attachment
            if attachment
                .lease()
                .is_some_and(|lease| lease.expires_at_ms <= nanocode_platform::unix_millis()) =>
        {
            let lease = attachment.lease().ok_or(Error::NotFound)?;
            control::Lease::Expired {
                expires_at_ms: lease.expires_at_ms,
                workbench: lease.workbench,
                development: lease.development.clone(),
            }
        }
        Attachment::Issued { lease, .. } => control::Lease::Issued {
            expires_at_ms: lease.expires_at_ms,
            workbench: lease.workbench,
            development: lease.development.clone(),
        },
        Attachment::Connected { lease, .. } => control::Lease::Connected {
            expires_at_ms: lease.expires_at_ms,
            workbench: lease.workbench,
            development: lease.development.clone(),
        },
        Attachment::Ready { lease, .. } => control::Lease::Ready {
            expires_at_ms: lease.expires_at_ms,
            workbench: lease.workbench,
            development: lease.development.clone(),
        },
    };
    Ok(control::View {
        binding: hand_binding(&state.binding),
        available: control::provider(&policy.provider).is_ok(),
        policy,
        revision: state.revision,
        review,
        lease,
    })
}

fn authorization(binding: &SessionBinding) -> Value {
    json!({"op":"session","scope":binding.context().scope(),"session":binding.session(),"command":{"op":"hand_authorize","binding":binding}})
}

fn catalog_frame(frame: &str, lease: &Lease, max: usize) -> Result<String, Error> {
    let catalog = RemoteCatalog::decode(frame, max).map_err(wire_error)?;
    let expected = lease.tools()?;
    if !catalog.tools_only
        || !catalog.tool_selection
        || serde_json::to_value(&catalog.definitions)? != serde_json::to_value(&expected)?
    {
        return Err(Error::InvalidInput(
            "hand must offer exactly the tools-only catalog its grant approved".into(),
        ));
    }
    RemoteFrame::Catalog {
        definitions: expected,
        name: Some("workbench".into()),
        workspace: None,
        runtime_id: catalog.runtime_id,
        max_frame_bytes: catalog.max_frame_bytes,
        resumable: false,
        tool_selection: true,
        cancels_calls: catalog.cancels_calls,
        caches_local_tools: false,
        job_notices: false,
        environment: None,
        capabilities: vec![],
        tools_only: true,
        version: None,
        host: None,
    }
    .encode(max)
    .map_err(wire_error)
}

fn context(binding: &SessionBinding, context: &RemoteContext) -> Result<(), Error> {
    binding.check_call(&context.session_id)?;
    binding.check_call(
        context
            .root_session_id
            .as_deref()
            .unwrap_or(&context.session_id),
    )?;
    if context.call_id.is_empty() || context.turn_id.as_deref().is_none_or(str::is_empty) {
        return Err(Error::AccessDenied);
    }
    Ok(())
}

fn outgoing(
    binding: &SessionBinding,
    lease: &Lease,
    text: &str,
    max: usize,
) -> Result<RemoteFrame, Error> {
    let mut frame = RemoteFrame::decode(text, max).map_err(wire_error)?;
    match &mut frame {
        RemoteFrame::Ack { .. } => {}
        RemoteFrame::Request {
            operation,
            resumable,
            ..
        } => {
            *resumable = false;
            match operation {
                RemoteOperation::Call {
                    name,
                    input,
                    context: call,
                    selected_tools,
                    ..
                } if name == "workbench_run" => {
                    context(binding, call)?;
                    org_harness_workbench::artifacts::validate_invocation(input)?;
                    *selected_tools = Some(lease.names()?);
                }
                RemoteOperation::Call {
                    name,
                    context: call,
                    selected_tools,
                    ..
                } if lease.development.is_some() && development::TOOLS.contains(&name.as_str()) => {
                    context(binding, call)?;
                    *selected_tools = Some(lease.names()?);
                }
                RemoteOperation::BeginTurn { session_id }
                | RemoteOperation::DetachTurn { session_id }
                | RemoteOperation::CancelTurn { session_id, .. }
                | RemoteOperation::Cancel { session_id }
                | RemoteOperation::CancelCall { session_id, .. }
                | RemoteOperation::EndTurn { session_id, .. }
                | RemoteOperation::Notices { session_id, .. } => binding.check_call(session_id)?,
                _ => return Err(Error::AccessDenied),
            }
        }
        _ => return Err(Error::AccessDenied),
    }
    Ok(frame)
}

fn digest(token: &str) -> String {
    nanocode_digest::blake3(token.as_bytes())
        .to_hex()
        .to_string()
}
fn wire_error(error: impl std::fmt::Display) -> Error {
    Error::InvalidInput(error.to_string())
}
fn budget(required: usize, allowed: usize) -> Result<(), Error> {
    if required > allowed {
        return Err(Error::BudgetExceeded { required, allowed });
    }
    Ok(())
}
async fn load(sql: &dyn Sql) -> Result<(State, String), Error> {
    let rows = sql
        .run(
            SqlAccess::Read,
            "hand.load",
            &[SqlStatement {
                sql: "SELECT state FROM org_hand_host WHERE id = 1",
                params: vec![],
            }],
        )
        .await?;
    let encoded = rows
        .first()
        .and_then(|rows| rows.first())
        .and_then(|row| row.first())
        .and_then(Option::as_ref)
        .ok_or(Error::NotFound)?;
    Ok((serde_json::from_str(encoded)?, encoded.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use org_harness::{
        AccountId, ContextSnapshot, OrganizationId, PrincipalId, ProjectId, Revision, Scope,
        SessionId, TaskId,
    };

    const SESSION: &str = "019b0000-0000-7000-8000-000000000001";
    const MAX: usize = 1 << 20;

    fn binding() -> SessionBinding {
        let scope = Scope::new(
            OrganizationId::new("org").unwrap(),
            PrincipalId::new("owner").unwrap(),
            ProjectId::new("project").unwrap(),
        );
        let context = ContextSnapshot::new(
            scope,
            TaskId::new("task").unwrap(),
            AccountId::new("account").unwrap(),
            Revision::new("v1").unwrap(),
            vec![],
            "Operating policy.".into(),
        )
        .unwrap();
        SessionBinding::new(SessionId::new(SESSION).unwrap(), context)
    }

    fn lease(development: bool) -> Lease {
        let workbench = serde_json::from_value(json!({"request_bytes":65536,"result_bytes":65536,
            "file_bytes":65536,"workspace_bytes":1048576,"paths":64,"path_bytes":1024,"fuel":1000000,
            "operations":10000,"depth":32,"memory_bytes":16777216,"timeout_ms":5000,"slice":1000}))
        .unwrap();
        Lease {
            expires_at_ms: u64::MAX,
            workbench,
            development: development.then(|| development::Limits {
                root: "/home/agent".into(),
                max_sessions: 4,
                output_bytes: 65536,
                max_yield_ms: 30_000,
            }),
        }
    }

    fn catalog(lease: &Lease) -> String {
        RemoteFrame::Catalog {
            definitions: lease.tools().unwrap(),
            name: Some("workbench".into()),
            workspace: None,
            runtime_id: None,
            max_frame_bytes: None,
            resumable: false,
            tool_selection: true,
            cancels_calls: false,
            caches_local_tools: false,
            job_notices: false,
            environment: None,
            capabilities: vec![],
            tools_only: true,
            version: None,
            host: None,
        }
        .encode(MAX)
        .unwrap()
    }

    fn call(name: &str) -> String {
        json!({"type":"request","id":7,"operation":{"Call":{"name":name,"input":{"cmd":"true"},
            "context":{"model":"m","session_id":SESSION,"call_id":"c","turn_id":"t",
            "output_token_budget":1000,"instruction_revision":null,"host_context":null}}}})
        .to_string()
    }

    #[test]
    fn lease_without_development_refuses_shell_catalog_and_calls() {
        let (plain, dev) = (lease(false), lease(true));
        assert!(catalog_frame(&catalog(&plain), &plain, MAX).is_ok());
        assert!(catalog_frame(&catalog(&dev), &dev, MAX).is_ok());
        assert!(catalog_frame(&catalog(&dev), &plain, MAX).is_err());
        assert!(catalog_frame(&catalog(&plain), &dev, MAX).is_err());
        for name in development::TOOLS {
            assert!(outgoing(&binding(), &plain, &call(name), MAX).is_err());
            let RemoteFrame::Request {
                operation: RemoteOperation::Call { selected_tools, .. },
                ..
            } = outgoing(&binding(), &dev, &call(name), MAX).unwrap()
            else {
                panic!("call frame expected");
            };
            assert_eq!(selected_tools.unwrap(), dev.names().unwrap());
        }
        let mut stored = serde_json::to_value(&plain).unwrap();
        assert!(stored.get("development").is_none());
        stored["development"] = json!({"root":"/home/agent/../root","max_sessions":4,
            "output_bytes":65536,"max_yield_ms":30000});
        let tampered: Lease = serde_json::from_value(stored).unwrap();
        assert!(tampered.tools().is_err());
    }
}
