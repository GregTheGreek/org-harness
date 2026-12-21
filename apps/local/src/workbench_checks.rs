use crate::{Result, desk::Policy, fixture};
use nanocode_tool_host::{FunctionHandler, ToolContext, embedded::HostFuture};
use org_harness::{Error, SessionBinding, prompt::TurnAuthorization};
use org_harness_workbench::{Limits, Workbench};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

struct Authority {
    checks: AtomicU64,
    revoke_at: u64,
}
impl TurnAuthorization for Authority {
    fn check<'a>(
        &'a self,
        _: &'a SessionBinding,
    ) -> HostFuture<'a, std::result::Result<(), Error>> {
        Box::pin(async move {
            if self.checks.fetch_add(1, Ordering::SeqCst) >= self.revoke_at {
                Err(Error::AccessDenied)
            } else {
                Ok(())
            }
        })
    }
}
fn authority(revoke_at: u64) -> Arc<Authority> {
    Arc::new(Authority {
        checks: AtomicU64::new(0),
        revoke_at,
    })
}
fn workbench(limits: Limits) -> Result<Workbench> {
    Ok(Workbench::new(
        fixture::binding()?,
        authority(u64::MAX),
        limits,
    )?)
}
async fn call(tool: &Workbench, request: Value) -> std::result::Result<Value, String> {
    tool.call(
        "workbench_run",
        request,
        ToolContext::new("check", fixture::SESSION, "call", &[], usize::MAX),
    )
    .await
}
fn request(script: &str) -> Value {
    json!({"script":script,"files":[],"outputs":[]})
}

#[test]
fn workbench_joins_files_and_reads_back_exact_outputs_without_persisting_scratch() -> Result<()> {
    nanocode_executor::Builder::new_current_thread().enable_all().build()?.block_on(async {
        let tool = workbench(Policy::local()?.workbench_limits()?)?;
        let joined = call(&tool, json!({
            "script":"awk -F, 'NR==FNR {names[$1]=$2; next} {sum[$1]+=$2} END {for (id in sum) print names[id] \",\" sum[id]}' accounts.csv spend.csv | sort > report.csv; jq -s 'add | sort_by(.id)' left.json right.json > joined.json",
            "files":[{"path":"accounts.csv","body":"a,Example A\nb,Example B\n"},{"path":"spend.csv","body":"b,9\na,7\na,5\n"},{"path":"left.json","body":"[{\"id\":2}]"},{"path":"right.json","body":"[{\"id\":1}]"}],
            "outputs":["report.csv","joined.json"]
        })).await?;
        assert_eq!(joined["completion"], "complete", "{joined}");
        assert_eq!(joined["files"][0]["body"], "Example A,12\nExample B,9\n");
        let body = joined["files"][0]["body"].as_str().unwrap();
        assert_eq!(joined["files"][0]["bytes"], body.len());
        assert_eq!(joined["files"][0]["sha256"].as_str().unwrap().len(), 64);
        assert_eq!(serde_json::from_str::<Value>(joined["files"][1]["body"].as_str().unwrap())?, json!([{"id":1},{"id":2}]));
        let next = call(&tool, request("cat report.csv")).await?;
        assert_eq!(next["completion"], "incomplete", "{next}");
        let empty = call(&tool, json!({"script":": > empty.txt", "files":[], "outputs":["empty.txt"]})).await?;
        assert_eq!(empty["files"][0]["body"], "");
        assert_eq!(empty["completion"], "complete");
        Ok(())
    })
}

#[test]
fn workbench_has_no_host_files_network_credentials_or_process_escape() -> Result<()> {
    nanocode_executor::Builder::new_current_thread().enable_all().build()?.block_on(async {
        let tool = workbench(Policy::local()?.workbench_limits()?)?;
        for script in ["cat /etc/passwd", "cat /proc/self/environ", "cat ~/.codex/auth.json", "ln -s /etc/passwd escape; cat escape", "curl https://example.invalid", "python3 -c 'print(1)'", "node -e 'console.log(1)'", "git status", "/bin/cat /etc/passwd"] {
            let result = call(&tool, request(script)).await?;
            assert_eq!(result["completion"], "incomplete", "{script}: {result}");
        }
        let env = call(&tool, request("printf '%s|%s|%s' \"$ANTHROPIC_API_KEY\" \"$OPENAI_API_KEY\" \"$PATH\"")).await?;
        assert_eq!(env["stdout"], "||/usr/bin:/bin");
        for path in ["../outside", "/etc/passwd", "a/../b", "a//b", "a\\b", ".", "a\0b"] {
            assert!(call(&tool, json!({"script":"true","files":[{"path":path,"body":"x"}],"outputs":[]})).await.unwrap_err().contains("invalid scratch path"));
        }
        assert!(call(&tool, json!({"script":"true","files":[{"path":"same","body":"a"},{"path":"same","body":"b"}],"outputs":[]})).await.unwrap_err().contains("duplicate"));
        assert!(call(&tool, json!({"script":"true","files":[],"outputs":[],"env":{"SECRET":"x"}})).await.unwrap_err().contains("unknown field"));
        Ok(())
    })
}

#[test]
fn workbench_limits_and_missing_outputs_cannot_report_complete() -> Result<()> {
    nanocode_executor::Builder::new_current_thread().enable_all().build()?.block_on(async {
        let mut limits = Policy::local()?.workbench_limits()?;
        limits.fuel = 1000.try_into()?;
        limits.timeout_ms = 30.try_into()?;
        limits.file_bytes = 64.try_into()?;
        limits.workspace_bytes = 80.try_into()?;
        limits.paths = 3.try_into()?;
        let tool = workbench(limits)?;
        for script in ["while true; do :; done", "sleep 10", "printf '%0100d' 0 > big", "printf '%050d' 0 > a; printf '%050d' 0 > b", "touch a b c d"] {
            let result = call(&tool, request(script)).await?;
            assert_eq!(result["completion"], "incomplete", "{script}: {result}");
        }
        let missing = call(&tool, json!({"script":"true","files":[],"outputs":["missing"]})).await?;
        assert_eq!(missing["completion"], "incomplete");
        assert_eq!(missing["missing_outputs"], json!(["missing"]));
        assert!(call(&tool, json!({"script":"true","files":[{"path":"big","body":"a".repeat(65)}],"outputs":[]})).await.unwrap_err().contains("file byte limit"));
        limits.result_bytes = 128.try_into()?;
        assert!(call(&workbench(limits)?, request("printf '%0500d' 0")).await.unwrap_err().contains("no files saved"));
        limits.request_bytes = 10.try_into()?;
        assert!(call(&workbench(limits)?, request("true")).await.unwrap_err().contains("input requires"));
        Ok(())
    })
}

#[test]
fn workbench_checks_identity_membership_and_task_permit_before_and_after_execution() -> Result<()> {
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let limits = Policy::local()?.workbench_limits()?;
            for revoke_at in [0, 1] {
                let gate = authority(revoke_at);
                let tool = Workbench::new(fixture::binding()?, gate.clone(), limits)?;
                assert!(
                    call(&tool, request("printf PRIVATE"))
                        .await
                        .unwrap_err()
                        .contains("not authorized")
                );
                assert_eq!(gate.checks.load(Ordering::SeqCst), revoke_at + 1);
            }
            let gate = authority(1);
            let tool = Workbench::new(fixture::binding()?, gate.clone(), limits)?;
            let failed = call(
                &tool,
                json!({"script":"printf '\\377' > binary", "files":[], "outputs":["binary"]}),
            )
            .await;
            assert!(failed.unwrap_err().contains("not authorized"));
            assert_eq!(gate.checks.load(Ordering::SeqCst), 2);
            let gate = authority(u64::MAX);
            let tool = Workbench::new(fixture::binding()?, gate.clone(), limits)?
                .authorization(authority(0));
            assert!(
                call(&tool, request("true"))
                    .await
                    .unwrap_err()
                    .contains("not authorized")
            );
            let result = tool
                .call(
                    "workbench_run",
                    request("true"),
                    ToolContext::new("check", "foreign", "call", &[], usize::MAX),
                )
                .await;
            assert!(result.unwrap_err().contains("bound session"));
            assert_eq!(gate.checks.load(Ordering::SeqCst), 1);
            let result = tool
                .call(
                    "workbench_run",
                    request("true"),
                    ToolContext::new("check", fixture::SESSION, "call", &[], usize::MAX)
                        .with_root_session_id(Some("foreign")),
                )
                .await;
            assert!(result.unwrap_err().contains("bound session"));
            assert_eq!(gate.checks.load(Ordering::SeqCst), 1);
            let tool = Arc::new(workbench(limits)?);
            let (running, denied) = nanocode_sync::future::join(
                call(&tool, request("sleep 0.1")),
                call(&tool, request("true")),
            )
            .await;
            running?;
            assert!(denied.unwrap_err().contains("in progress"));
            assert_eq!(
                call(&tool, request("true")).await?["completion"],
                "complete"
            );
            Ok(())
        })
}
