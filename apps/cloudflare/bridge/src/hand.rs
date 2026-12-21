use crate::Limits;
use nanocode_code_mode::remote::{RemoteCatalog, RemoteContext, RemoteFrame, RemoteOperation};
use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
use org_harness::{Error, SessionBinding};
use org_harness_workbench::{Limits as WorkbenchLimits, control};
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
            org_harness_workbench::definition(workbench)?;
            advance(&mut state)?;
            let token = format!(
                "{}{}",
                nanocode_platform::uuid_v4().simple(),
                nanocode_platform::uuid_v4().simple()
            );
            state.attachment = Attachment::Issued {
                token_hash: digest(&token),
                lease: Lease {
                    expires_at_ms,
                    workbench,
                },
            };
            json!({"token":token,"binding":state.binding,"workbench":workbench,"expires_at_ms":expires_at_ms})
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
            let catalog = catalog_frame(&catalog, lease.workbench, limits.state_bytes.get())?;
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
            let tool = org_harness_workbench::definition(lease.workbench)?;
            return Ok(
                json!({"authorization":authorization(&state.binding),"tools":[{
                    "name":tool.name(),"description":tool.description(),"parameters":tool.parameters(),"effect":"external"
                }],"instructions":"An authenticated offline workbench is attached. Invoke it inside Code Mode with tools.workbench_run({hand: \"workbench\", script, files, outputs}). It is a tools-only hand, not a JavaScript execution host. Direct host invocation is not supported. Verify returned completion, exit, output bodies and truncation before using artifacts_write. This attachment grants no access to host files, network, other sessions, shared-memory publication, action approval or task acceptance.","configuration":{
                    "provider":provider,"hands":true,"code_mode":true,"host_cells":true,"claude_orchestration":"code_mode","codex_orchestration":"code_mode","attached_hands":[{"connection":connection,"hand":"workbench"}],
                    "hand_tools":{"claude":{"include":["workbench_run"]},"codex":{"include":["workbench_run"]}}
                }}),
            );
        }
        Command::Send { connection, frames } => {
            state.attachment.check(&connection)?;
            if !matches!(state.attachment, Attachment::Ready { .. }) {
                return Err(Error::AccessDenied);
            }
            let frames = frames
                .into_iter()
                .map(|frame| outgoing(&state.binding, &frame, limits.state_bytes.get()))
                .collect::<Result<Vec<_>, _>>()?;
            return Ok(json!({"frames":frames}));
        }
        Command::Receive { connection, frames } => {
            state.attachment.check(&connection)?;
            if !matches!(state.attachment, Attachment::Ready { .. }) {
                return Err(Error::AccessDenied);
            }
            for frame in &frames {
                let frame =
                    RemoteFrame::decode(frame, limits.result_bytes.get()).map_err(wire_error)?;
                if !matches!(frame, RemoteFrame::Reply { .. } | RemoteFrame::Ack { .. }) {
                    return Err(Error::AccessDenied);
                }
            }
            return Ok(json!({"frames":frames}));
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
            control::Lease::Expired {
                expires_at_ms: attachment.lease().ok_or(Error::NotFound)?.expires_at_ms,
                workbench: attachment.lease().ok_or(Error::NotFound)?.workbench,
            }
        }
        Attachment::Issued { lease, .. } => control::Lease::Issued {
            expires_at_ms: lease.expires_at_ms,
            workbench: lease.workbench,
        },
        Attachment::Connected { lease, .. } => control::Lease::Connected {
            expires_at_ms: lease.expires_at_ms,
            workbench: lease.workbench,
        },
        Attachment::Ready { lease, .. } => control::Lease::Ready {
            expires_at_ms: lease.expires_at_ms,
            workbench: lease.workbench,
        },
    };
    Ok(control::View {
        binding: state.binding.clone(),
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

fn catalog_frame(frame: &str, limits: WorkbenchLimits, max: usize) -> Result<String, Error> {
    let catalog = RemoteCatalog::decode(frame, max).map_err(wire_error)?;
    let expected = org_harness_workbench::definition(limits)?;
    if !catalog.tools_only
        || !catalog.tool_selection
        || catalog.definitions.len() != 1
        || serde_json::to_value(&catalog.definitions[0])? != serde_json::to_value(&expected)?
    {
        return Err(Error::InvalidInput(
            "hand must offer exactly the approved tools-only workbench catalog".into(),
        ));
    }
    RemoteFrame::Catalog {
        definitions: vec![expected],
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

fn outgoing(binding: &SessionBinding, text: &str, max: usize) -> Result<String, Error> {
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
                    context: call,
                    selected_tools,
                    ..
                } if name == "workbench_run" => {
                    context(binding, call)?;
                    *selected_tools = Some(vec!["workbench_run".into()]);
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
    frame.encode(max).map_err(wire_error)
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
