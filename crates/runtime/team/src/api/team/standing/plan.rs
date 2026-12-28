use super::*;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Plan {
    List {
        limit: Option<NonZeroU32>,
        after: Option<TaskId>,
    },
    Propose {
        assignment: TaskId,
        revision: u64,
        procedure: ProcedureId,
        expected: Revision,
        instruction: String,
        cron: String,
        runs: NonZeroU32,
        #[serde(default)]
        accounts: Vec<AccountId>,
    },
    Retire {
        assignment: TaskId,
        revision: u64,
    },
}

impl Team {
    pub async fn standing_plan(
        &self,
        principal: &PrincipalId,
        session: &SessionId,
        host: Host,
        plan: Plan,
    ) -> Result<Value> {
        let binding = self.foreground_binding(principal, session).await?;
        let scope = binding.context().scope();
        if scope.project() != &host.project || !principal.is_member() {
            return Err(Error::AccessDenied.into());
        }
        let store = self.catalog(scope).await?;
        store.check(&binding).await?;
        match plan {
            Plan::List { limit, after } => {
                self.standing_list(
                    principal,
                    &host.project,
                    Page {
                        limit: limit.unwrap_or(self.policy.memory_page_items),
                        after,
                    },
                )
                .await
            }
            Plan::Retire {
                assignment,
                revision,
            } => {
                let state: State = source::load(self, &("standing", scope, &assignment)).await?;
                state.expect(revision)?;
                if matches!(state.phase, Phase::Empty | Phase::Running { .. }) {
                    return Err(Error::RevisionConflict.into());
                }
                Ok(
                    json!({"status":"proposed","assignment":assignment,"revision":revision,
                    "change":"revoke","requires_owner_confirmation":true,"changed":false}),
                )
            }
            Plan::Propose {
                assignment,
                revision,
                procedure,
                expected,
                instruction,
                cron,
                runs,
                accounts,
            } => {
                let pin = store.read().await?.ok_or(Error::NotFound)?.pin()?;
                let schedule = Schedule::proposed(&*self.sql, scope, cron).await?;
                let pages = u32::try_from(accounts.len()).map_err(|_| Error::InvalidRecord)?;
                let budget = Budget {
                    runs,
                    timeout_ms: host.timeout_ms,
                    request_bytes: host.request_bytes,
                    max_tokens: host.max_tokens,
                    pages,
                    page_items: self.policy.memory_page_items,
                };
                let draft = Assignment {
                    procedure,
                    expected,
                    pin,
                    instruction,
                    schedule,
                    accounts,
                    memory: vec![],
                    budget,
                };
                let control = Control::Preview {
                    revision,
                    assignment: Box::new(draft),
                };
                let view = Box::pin(self.standing_from(
                    principal,
                    assignment.clone(),
                    super::super::super::now()?,
                    host,
                    Command::Control { control },
                    Some(session),
                ))
                .await?;
                let review = &view["review"];
                Ok(
                    json!({"status":"preview","assignment":assignment,"revision":view["revision"],
                    "dates":review["local"],"warning":review["warning"],"schedule":review["assignment"]["schedule"],
                    "budget":review["assignment"]["budget"],"requires_owner_confirmation":true,"active":false}),
                )
            }
        }
    }
}
