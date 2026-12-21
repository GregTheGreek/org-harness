#![cfg(not(target_family = "wasm"))]
use nanocode::{BackendId, ModelSelection, RuntimeBackend};
use org_harness::{
    AccountId, ContextSnapshot, OrganizationId, PrincipalId, ProjectId, Revision, Scope,
    SessionBinding, SessionId, TaskId, prompt::HarnessPolicy,
};
use std::sync::Arc;

struct MissingHooks;
impl RuntimeBackend for MissingHooks {
    fn id(&self) -> BackendId {
        BackendId::new("unprotected")
    }
    fn default_model(&self) -> ModelSelection {
        ModelSelection::new(self.id(), "model")
    }
    fn validate_model(&self, _: &str) -> nanocode::agent::Result<()> {
        Ok(())
    }
    fn checkpoint_format(&self) -> Option<Arc<dyn nanocode::durability::CheckpointFormat>> {
        None
    }
    fn build(
        &self,
        _: nanocode_agent::configuration::RuntimeRequest,
    ) -> nanocode::backend::BackendFuture<nanocode_agent::configuration::AgentResult> {
        panic!("unsupported backend must not build")
    }
}
#[test]
fn missing_native_hooks_fail_during_composition_before_runtime_build()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../output/hook-setup")
                .join(nanocode::platform::uuid_v7().to_string());
            let (_sessions, logs) = nanocode::gates::gate_sessions(
                nanocode::gates::home_gates(&root).await?,
                Arc::new(nanocode::gates::ClaudeExtract::new(Vec::new())),
            );
            let scope = Scope::new(
                OrganizationId::new("org")?,
                PrincipalId::new("member")?,
                ProjectId::new("project")?,
            );
            let binding = SessionBinding::new(
                SessionId::new("session")?,
                ContextSnapshot::new(
                    scope,
                    TaskId::new("task")?,
                    AccountId::new("imports")?,
                    Revision::new("policy")?,
                    vec![],
                    "Only authorized work".into(),
                )?,
            );
            let result = org_harness::compose_harness(
                |_| Ok(MissingHooks),
                HarnessPolicy::new(&binding)?,
                MissingHooks.default_model(),
                Arc::clone(logs.facts()),
                None,
                vec![],
            )
            .await;
            let Err(error) = result else {
                panic!("unsupported backend was enabled");
            };
            assert!(
                error
                    .to_string()
                    .contains("native turn-start, resume, pre-tool and stop guards are required")
            );
            Ok(())
        })
}
