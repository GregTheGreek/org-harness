use crate::Result;
use nanocode::code_mode::remote::{SocketPolicy, SocketTransport, serve_accept};
use nanocode::{FunctionHandler, FunctionTool, RemoteCodeModeHost, Tools};
use nanocode_tool_host::{
    ToolContext,
    embedded::{CodeModeHostError, HostFuture},
};
use nanocode_tool_runtime::attachment::AttachmentTarget;
use org_harness::{
    Revision, SessionBinding,
    evidence::{SourcePage, SourceReader},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadArgs {
    account: String,
}

struct FixtureReader {
    path: PathBuf,
    binding: SessionBinding,
    calls: Arc<AtomicU64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FixturePages {
    pages: Vec<SourcePage<Value>>,
}

fn source_result(contents: &str, binding: &SessionBinding) -> Result<Value, String> {
    let fixture: FixturePages =
        serde_json::from_str(contents).map_err(|error| error.to_string())?;
    let mut reader = SourceReader::new(
        binding.context().read_account().clone(),
        Revision::new("fixture-v1").map_err(|error| error.to_string())?,
    );
    for page in fixture.pages {
        reader.accept(page).map_err(|error| error.to_string())?;
    }
    let mut result = serde_json::to_value(reader.coverage()).map_err(|error| error.to_string())?;
    result["synthetic"] = json!(true);
    result["account"] = json!(binding.context().read_account());
    Ok(result)
}

impl FunctionHandler for FixtureReader {
    fn call<'a>(
        &'a self,
        _name: &'a str,
        input: Value,
        context: ToolContext<'a>,
    ) -> HostFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            self.binding
                .check_call(context.session_id())
                .map_err(|error| error.to_string())?;
            let args: ReadArgs =
                serde_json::from_value(input).map_err(|error| error.to_string())?;
            if args.account != self.binding.context().read_account().as_str() {
                return Err("account is not authorized for this session".to_owned());
            }
            let contents = nanocode_executor::fs::read_to_string(&self.path)
                .await
                .map_err(|error| error.to_string())?;
            let value = source_result(&contents, &self.binding)?;
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(value)
        })
    }
}

pub struct Hand {
    pub host: RemoteCodeModeHost,
    pub task: nanocode_executor::JoinHandle<Result<(), CodeModeHostError>>,
    pub reads: Arc<AtomicU64>,
}

pub async fn connect(
    workspace: &Path,
    binding: &SessionBinding,
    policy: SocketPolicy,
) -> Result<Hand> {
    let listener = nanocode_executor::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let token = nanocode_platform::uuid_v4().to_string();
    let reads = Arc::new(AtomicU64::new(0));
    let tool = FunctionTool::new(
        "demo_source_read",
        "Read the fixed synthetic paginated source for the authorized demo account. Inspect coverage: incomplete reads and source failures are not empty successful reads. No arbitrary paths, network calls, or writes are available.",
        json!({"type":"object","properties":{"account":{"type":"string"}},"required":["account"],"additionalProperties":false}),
        Arc::new(FixtureReader {
            path: workspace.join("source.json"),
            binding: binding.clone(),
            calls: Arc::clone(&reads),
        }),
    );
    let tools = Tools::builder().without_defaults().tool(tool).build()?;
    let directory = workspace.to_owned();
    let hand_token = token.clone();
    let task = nanocode_executor::spawn(async move {
        serve_accept(&listener, &hand_token, &directory, tools, policy).await
    });
    let transport = match SocketTransport::connect(
        AttachmentTarget::new(format!("ws://{address}"), token)?,
        policy,
    )
    .await
    {
        Ok(transport) => transport,
        Err(error) => {
            task.abort();
            return Err(error.into());
        }
    };
    Ok(Hand {
        host: transport.into_host(),
        task,
        reads,
    })
}

pub async fn connect_empty(workspace: &Path, policy: SocketPolicy) -> Result<Hand> {
    connect_tools(workspace, policy, Vec::new()).await
}

pub async fn connect_tools(
    workspace: &Path,
    policy: SocketPolicy,
    offered: Vec<FunctionTool>,
) -> Result<Hand> {
    let listener = nanocode_executor::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let token = nanocode_platform::uuid_v4().to_string();
    let mut tools = Tools::builder().without_defaults();
    for tool in offered {
        tools = tools.tool(tool);
    }
    let tools = tools.build()?;
    let directory = workspace.to_owned();
    let hand_token = token.clone();
    let task = nanocode_executor::spawn(async move {
        serve_accept(&listener, &hand_token, &directory, tools, policy).await
    });
    let transport = match SocketTransport::connect(
        AttachmentTarget::new(format!("ws://{address}"), token)?,
        policy,
    )
    .await
    {
        Ok(transport) => transport,
        Err(error) => {
            task.abort();
            return Err(error.into());
        }
    };
    Ok(Hand {
        host: transport.into_host(),
        task,
        reads: Arc::new(AtomicU64::new(0)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_coverage_checks_every_page_and_preserves_partial_evidence() -> Result<()> {
        let binding = crate::fixture::binding()?;
        let complete = source_result(crate::fixture::SOURCE, &binding)?;
        assert_eq!(complete["coverage"], "complete");
        assert_eq!(complete["pages"], 2);
        assert_eq!(complete["records"].as_array().unwrap().len(), 2);
        let mut partial: Value = serde_json::from_str(crate::fixture::SOURCE)?;
        partial["pages"][1]["result"] = json!({"state":"unavailable","kind":"rate_limit","repair":"retry after the provider's specified window"});
        let result = source_result(&partial.to_string(), &binding)?;
        assert_eq!(result["coverage"], "incomplete");
        assert_eq!(result["records"].as_array().unwrap().len(), 1);
        assert!(result["reason"].as_str().unwrap().contains("RateLimit"));
        partial["pages"][1]["account"] = json!("foreign");
        assert!(source_result(&partial.to_string(), &binding).is_err());
        Ok(())
    }

    #[test]
    fn fixture_reader_denies_foreign_scope_before_accessing_disk() -> Result<()> {
        let reader = FixtureReader {
            path: PathBuf::from("not-an-accessible-fixture"),
            binding: crate::fixture::binding()?,
            calls: Arc::new(AtomicU64::new(0)),
        };
        nanocode_executor::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(async {
                for (session, input, expected) in [
                    (
                        "foreign",
                        json!({"account":"demo-crm"}),
                        "tool call does not belong",
                    ),
                    (
                        crate::fixture::SESSION,
                        json!({"account":"other"}),
                        "account is not authorized",
                    ),
                    (
                        crate::fixture::SESSION,
                        json!({"account":"demo-crm","path":"secret"}),
                        "unknown field",
                    ),
                ] {
                    let result = reader
                        .call(
                            "demo_source_read",
                            input,
                            ToolContext::new("fixture", session, "call-1", &[], usize::MAX),
                        )
                        .await;
                    assert!(result.unwrap_err().contains(expected));
                }
                assert_eq!(reader.calls.load(Ordering::SeqCst), 0);
            });
        Ok(())
    }
}
