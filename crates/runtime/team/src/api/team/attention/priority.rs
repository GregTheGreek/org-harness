use super::*;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Priorities {
    project: Option<Pin>,
    organization: Option<Pin>,
}

pub(super) struct Selected {
    pub receipt: Value,
    pub guidance: Value,
    space: MemoryScope,
    pin: Pin,
}

impl Selected {
    pub(super) fn guard(&self, writes: &mut source::Writes) -> Result<()> {
        self.pin.guard(&self.space, writes)
    }
}

impl Policy {
    pub(super) async fn priority(&self, team: &Team, scope: &Scope) -> Result<Option<Selected>> {
        let Some(settings) = &self.priorities else {
            return Ok(None);
        };
        if self.task_mode().is_some() || self.preparation().is_some() {
            return Ok(None);
        }
        let (audience, space, pin) = if let Some(pin) = &settings.project {
            ("project", MemoryScope::project(scope), pin)
        } else if let Some(pin) = &settings.organization {
            ("organization", MemoryScope::organization(scope), pin)
        } else {
            return Err(Error::InvalidInput("Select a reviewed interruption rule".into()).into());
        };
        let memory = team
            .memory
            .scoped(team.directory.load().await?.authorize_scope(scope)?);
        let record = pin.read(&memory, &space).await?;
        let note = record.note()?;
        let Provenance::MemberReview { uncertainty, .. } = &note.provenance else {
            return Err(Error::AccessDenied.into());
        };
        Ok(Some(Selected {
            receipt: json!({"audience":audience,"id":pin.id,"revision":pin.revision}),
            guidance: json!({"rule":note.document,"limits":uncertainty}),
            space,
            pin: pin.clone(),
        }))
    }
}
