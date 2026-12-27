mod history;
use super::*;
use nanocode::{HarnessFamily, ModelSelection, ModelTransport, Thinking};
use org_harness::routing::{self, Action, Decision, Entry, Plan, Reason, Turn, Usage};

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    alternate: String,
    #[serde(default)]
    per_turn: bool,
    context_window: NonZeroU32,
    timeout_ms: NonZeroU32,
    max_tokens: NonZeroU32,
    effort: Option<Effort>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Effort {
    base: Thinking,
    light: Thinking,
}

impl Selection {
    fn route_family(&self) -> Result<(HarnessFamily, &'static str), Error> {
        match self.provider {
            Provider::Claude => Ok((HarnessFamily::Claude, "claude-")),
            Provider::Codex => Ok((HarnessFamily::Codex, "gpt-")),
            _ => Err(Error::InvalidInput(
                "adaptive routing requires a supported plan".into(),
            )),
        }
    }

    fn default_thinking(&self, model: &str) -> Result<Thinking, Error> {
        Ok(ModelSelection::new(self.route_family()?.0, model).default_thinking())
    }
}

impl Config {
    pub(super) fn validate(&self, base: &Selection) -> Result<(), Error> {
        let (family, prefix) = base.route_family()?;
        if self.alternate == base.model || self.timeout_ms.get() > i32::MAX as u32 {
            return Err(Error::InvalidInput(
                "routing requires distinct models and a valid deadline".into(),
            ));
        }
        for id in [&base.model, &self.alternate] {
            if !id.starts_with(prefix)
                || id.len() == prefix.len()
                || !id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.' | b'_'))
            {
                return Err(Error::InvalidInput(
                    "both routing models must belong to the admitted provider".into(),
                ));
            }
            if self.per_turn {
                let known = match base.provider {
                    Provider::Claude => ModelSelection::new(family.clone(), id)
                        .as_claude()
                        .is_some_and(|model| model.as_str() == id),
                    Provider::Codex => {
                        nanocode::Model::known(id).is_some_and(|model| model.as_str() == id)
                    }
                    _ => false,
                };
                if !known {
                    return Err(Error::InvalidInput(
                        "per-turn routing requires canonical SDK models".into(),
                    ));
                }
            }
            if let Some(effort) = &self.effort {
                let levels = Thinking::ALL;
                let position = |thinking| levels.iter().position(|t| *t == thinking);
                if position(effort.light) >= position(effort.base)
                    || !matches!(
                        effort.base,
                        Thinking::Low
                            | Thinking::Medium
                            | Thinking::High
                            | Thinking::Xhigh
                            | Thinking::Max
                    )
                {
                    return Err(Error::InvalidInput(
                        "routing needs a supported lower reasoning effort".into(),
                    ));
                }
                let model = ModelSelection::new(family.clone(), id);
                for level in [effort.base, effort.light] {
                    model
                        .capabilities(ModelTransport::Native)
                        .check_thinking(level)
                        .map_err(|error| Error::InvalidInput(error.to_string()))?;
                }
            }
        }
        Ok(())
    }
}

#[derive(Default, Deserialize, Serialize)]
pub(super) enum Phase {
    #[default]
    Disabled,
    Configured,
    Pending,
    Selecting,
    Charged,
    Reopening,
    Ready {
        charged: bool,
    },
}

impl Phase {
    pub(super) fn resolved(&self) -> bool {
        matches!(self, Self::Ready { .. } | Self::Disabled)
    }
    pub(super) fn cost(&self) -> u32 {
        u32::from(matches!(
            self,
            Self::Charged | Self::Ready { charged: true }
        ))
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Router {
    config: Config,
    pub last: Option<Receipt>,
    usage: Usage,
    compactions: usize,
    tool_failed: bool,
    tools: Vec<String>,
    history: Option<history::History>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Receipt {
    pub request: RequestId,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    previous_model: Option<String>,
    reason: Reason,
    charged: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    thinking: Option<Thinking>,
}

impl Router {
    pub(super) fn new(config: Config) -> Self {
        Self {
            config,
            last: None,
            usage: Usage::default(),
            compactions: 0,
            tool_failed: false,
            tools: Vec::new(),
            history: Some(history::History::default()),
        }
    }

    pub(super) fn admit(
        &self,
        config: Option<&Config>,
        configured_only: bool,
        hand: bool,
        policy: &Policy,
    ) -> Result<(), Error> {
        self.check_hand(hand)?;
        if configured_only {
            return Ok(());
        }
        if config != Some(&self.config) {
            return Err(Error::BindingConflict);
        }
        if self.config.timeout_ms >= policy.timeout_ms {
            return Err(Error::InvalidInput(
                "selector timeout must leave time for execution".into(),
            ));
        }
        Ok(())
    }

    fn check_hand(&self, hand: bool) -> Result<(), Error> {
        if hand
            && self
                .last
                .as_ref()
                .is_some_and(|r| r.model == self.config.alternate)
        {
            return Err(Error::BindingConflict);
        }
        Ok(())
    }

    fn history(&mut self) -> &mut history::History {
        self.history.get_or_insert_with(|| {
            let mut history = history::History::default();
            if let Some(last) = &self.last {
                history.import(
                    &last.request,
                    std::mem::take(&mut self.tools),
                    self.tool_failed,
                );
            }
            history
        })
    }

    pub(super) fn observe(&mut self, request: &RequestId, event: &Value) {
        self.tool_failed |= !self.history().observe(request, event);
        let data = &event["payload"];
        match event["type"].as_str() {
            Some("model.call.completed") => {
                let usage = &data["usage"];
                let details = &usage["input_tokens_details"];
                self.usage.input = usage["input_tokens"].as_u64().unwrap_or_default();
                self.usage.cache_read = details["cached_tokens"].as_u64().unwrap_or_default();
                self.usage.cache_write = details["cache_write_tokens"].as_u64().unwrap_or_default();
            }
            Some("model.compaction.completed") => self.compactions += 1,
            _ => {}
        }
    }

    fn plan(
        &mut self,
        history: &org_harness::conversation::Conversation,
        run: &Execution,
        hand: bool,
        inline_attachments: usize,
    ) -> Result<Plan, Error> {
        let (current, previous) = history.turns.split_last().ok_or(Error::InvalidRecord)?;
        let context = history.binding.context();
        self.check_hand(hand)?;
        let mut turn = Turn {
            text: current.prompt.clone(),
            attachments: context
                .attachments()
                .len()
                .checked_add(inline_attachments)
                .ok_or(Error::InvalidRecord)?,
            compactions: self.compactions,
            usage: self.usage,
            incomplete: !previous.is_empty() && self.usage.input == 0,
            ..Turn::default()
        };
        let signals = self.history();
        let flow = signals.collect(previous, &mut turn);
        if inline_attachments != 0 {
            signals.last_attachment = Some(current.request.clone());
        }
        if run.event.is_some()
            || run.request.as_str().starts_with("org-action-")
            || run.request.as_str().starts_with(super::research::PREFIX)
            || context.scope().principal().as_str().starts_with("space:")
        {
            return Ok(Plan::Base {
                reason: Reason::Automation,
            });
        }
        if hand
            || context.catalog().is_some()
            || run.requests_limit < 2
            || self.last.is_some() && !self.config.per_turn && self.config.effort.is_none()
        {
            return Ok(Plan::Base {
                reason: Reason::IneligibleModel,
            });
        }
        if run.recovering
            || previous.is_empty()
                && (history.binding.recovery().is_some() || history.binding.branch().is_some())
            || self.tool_failed
            || previous
                .last()
                .is_some_and(|t| !matches!(t.state, TurnState::Completed { .. }))
        {
            return Ok(Plan::Base {
                reason: Reason::UnsafeTurnContext,
            });
        }
        if let Some(last) = &self.last {
            turn.usage.context_max = if last.model.starts_with("claude-") {
                nanocode::claude::default_context_window_tokens(&last.model)
            } else {
                ModelSelection::new(HarnessFamily::Codex, &last.model)
                    .as_codex()
                    .map_or(0, |m| {
                        m.default_context_window_tokens()
                            .min(m.max_context_window_tokens())
                    })
            };
        }
        Ok(turn.plan_current(u64::from(self.config.context_window.get()), flow))
    }

    fn settle(
        &mut self,
        base: &Selection,
        run: &mut Execution,
        decision: Decision,
    ) -> Result<Value, Error> {
        let charged = run.route.cost() != 0;
        let light = decision.action == Action::Alternate;
        let previous = self.last.as_ref().map(|receipt| &receipt.model);
        let requested = if light {
            &self.config.alternate
        } else {
            &base.model
        };
        let model = if self.config.per_turn && !run.recovering {
            requested
        } else {
            previous.unwrap_or(requested)
        };
        let previous_model = previous.filter(|&old| old != model).cloned();
        let reopening = self.config.per_turn && run.recovering && previous.is_some();
        let resume = if reopening {
            "observe"
        } else if previous_model.is_some() {
            "select"
        } else {
            "verify"
        };
        let thinking = match &self.config.effort {
            None => None,
            Some(_) if decision.reason == Reason::ConfiguredModel => {
                Some(base.default_thinking(model)?)
            }
            Some(effort) => Some(if light { effort.light } else { effort.base }),
        };
        let receipt = Receipt {
            request: run.request.clone(),
            model: model.clone(),
            previous_model,
            reason: decision.reason,
            charged,
            thinking,
        };
        let mut reply = json!({"action":"run","route":receipt});
        if self.config.per_turn {
            reply["resume_model"] = json!(resume);
        }
        self.last = Some(receipt);
        self.tool_failed = false;
        self.tools.clear();
        self.usage = Usage::default();
        run.route = if reopening {
            Phase::Reopening
        } else {
            Phase::Ready { charged }
        };
        Ok(reply)
    }
}

#[derive(Deserialize)]
#[serde(tag = "step", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    Plan {
        hand: bool,
        #[serde(default)]
        inline_attachments: usize,
    },
    Charge {
        bytes: u64,
    },
    Resolve {
        answer: Option<String>,
    },
    Reopened {
        session_id: String,
        model: String,
        hand: bool,
    },
}

pub(super) async fn advance(
    state: &mut State,
    log: &ConversationLog,
    step: Step,
) -> Result<Value, Error> {
    let run = state.execution.as_mut().ok_or(Error::InvalidRecord)?;
    let Some(router) = state.router.as_mut() else {
        return Err(Error::AccessDenied);
    };
    match step {
        Step::Reopened {
            session_id,
            model,
            hand,
        } if matches!(run.route, Phase::Reopening) => {
            if session_id != state.binding.session().as_str()
                || model != state.selection.model && (hand || model != router.config.alternate)
            {
                return Err(Error::BindingConflict);
            }
            let receipt = router.last.as_mut().ok_or(Error::InvalidRecord)?;
            receipt.model = model;
            run.route = Phase::Ready { charged: false };
            if receipt.reason == Reason::ConfiguredModel && receipt.thinking.is_some() {
                receipt.thinking = Some(state.selection.default_thinking(&receipt.model)?);
                return Ok(json!({"authorized":true, "thinking":receipt.thinking}));
            }
            Ok(json!({"authorized":true}))
        }
        Step::Plan { hand, .. } if matches!(run.route, Phase::Configured) => {
            router.check_hand(hand)?;
            router.settle(
                &state.selection,
                run,
                Decision {
                    action: Action::Base,
                    reason: Reason::ConfiguredModel,
                },
            )
        }
        Step::Plan {
            hand,
            inline_attachments,
        } if matches!(run.route, Phase::Pending) => {
            match router.plan(&log.load().await?, run, hand, inline_attachments)? {
                Plan::Base { reason } => router.settle(
                    &state.selection,
                    run,
                    Decision {
                        action: Action::Base,
                        reason,
                    },
                ),
                Plan::Classify {
                    instructions,
                    prompt,
                } => {
                    let config = &router.config;
                    run.route = Phase::Selecting;
                    Ok(
                        json!({"action":"classify","model":config.alternate,"max_tokens":config.max_tokens,"timeout_ms":config.timeout_ms,"instructions":instructions,"prompt":prompt}),
                    )
                }
            }
        }
        Step::Charge { bytes }
            if matches!(run.route, Phase::Selecting)
                && bytes > 0
                && bytes <= u64::from(run.request_bytes)
                && run.requests_limit > 1 =>
        {
            run.route = Phase::Charged;
            Ok(json!({"authorized":true}))
        }
        Step::Resolve { answer }
            if matches!(run.route, Phase::Charged)
                || (answer.is_none() && matches!(run.route, Phase::Selecting)) =>
        {
            router.settle(
                &state.selection,
                run,
                routing::decide(answer.as_deref().unwrap_or("")),
            )
        }
        _ => Err(Error::AccessDenied),
    }
}
