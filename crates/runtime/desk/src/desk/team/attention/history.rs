use super::*;
use org_harness_runtime::work_history::{ActionHeading, TaskHeading, WorkHistory};

pub(super) trait Occupied {
    fn occupies(&self, route: &sources::Reply) -> bool;
}

impl Occupied for ActionHeading {
    fn occupies(&self, route: &sources::Reply) -> bool {
        self.account == route.account
            && matches!(&self.destination,
                actions::Destination::Reply { conversation, parent_message }
                if conversation == &route.conversation && parent_message == &route.parent_message)
    }
}

impl Team {
    fn prior_work(&self, scope: &Scope) -> WorkHistory {
        WorkHistory::new(self.sql.clone(), scope.clone(), self.policy.workspace_bytes)
    }

    pub(super) async fn attention_tasks(&self, scope: &Scope) -> Result<Vec<TaskHeading>> {
        Ok(self.prior_work(scope).tasks().await?)
    }

    pub(super) async fn attention_actions(&self, scope: &Scope) -> Result<Vec<ActionHeading>> {
        Ok(self.prior_work(scope).actions().await?)
    }

    pub(super) async fn attention_context(&self, scope: &Scope, now: i64) -> Result<Value> {
        let tasks = self.attention_tasks(scope).await?;
        let actions = self.attention_actions(scope).await?;
        let planning =
            planning::PlanningStore::open(self.sql.clone(), scope, self.policy.workspace_bytes)
                .await?
                .load()
                .await?;
        let suppressed = planning
            .suppressed
            .get(scope.project())
            .into_iter()
            .flatten()
            .filter(|(_, s)| s.active(now))
            .map(|(key, _)| key)
            .collect::<Vec<_>>();
        let mut context = json!({"tasks":tasks,"actions":actions,"suppressed":suppressed});
        desk::clock::review_context(&*self.sql, scope, &mut context).await?;
        Ok(context)
    }
}
