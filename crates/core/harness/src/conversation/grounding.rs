use super::*;
use nanocode_agent_core::events::{AgentEvent, AgentEventKind, ToolStatus};
use serde_json::{Value, json};

pub(super) const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS org_vision_observations (session TEXT NOT NULL, request TEXT NOT NULL, family TEXT NOT NULL, PRIMARY KEY(session,request,family))";
const MARK: &str = "INSERT INTO org_vision_observations (session,request,family)
    SELECT $1,$2,$3 WHERE $3 IN ('prompt','image') OR EXISTS (
        SELECT 1 FROM org_vision_observations WHERE session=$1 AND request=$2 AND family IN ('prompt','image'))
    ON CONFLICT(session,request,family) DO NOTHING";

#[derive(Deserialize)]
struct Outcome {
    tool: String,
    status: ToolStatus,
    #[serde(default)]
    structured_result: Value,
}

fn completed_tool(event: &AgentEvent) -> Option<String> {
    if event.kind != AgentEventKind::ToolResult {
        return None;
    }
    let result = event.decode_payload::<Outcome>().ok()?;
    if result.status != ToolStatus::Completed
        || result.structured_result["isError"] == true
        || result.structured_result["is_error"] == true
    {
        return None;
    }
    Some(result.tool.to_ascii_lowercase())
}

fn candidate(prompt: &str) -> bool {
    let text = prompt.to_ascii_lowercase();
    [
        "bbox",
        "bounding box",
        "checkbox",
        "contract",
        "diagram",
        "docusign",
        "extract",
        "form",
        "image",
        "layout",
        "ocr",
        "pdf",
        "read this",
        "screenshot",
        "signature",
        "visual",
        "w-9",
        "where",
    ]
    .iter()
    .any(|term| text.contains(term))
}

impl ConversationLog {
    async fn observe(&self, request: &RequestId, family: &str) -> Result<(), Error> {
        self.sql
            .transaction(
                "conversation.observe",
                &[SqlStatement {
                    sql: MARK,
                    params: vec![self.binding.session().as_str(), request.as_str(), family],
                }],
            )
            .await?;
        Ok(())
    }

    pub async fn observe_prompt(&self, request: &RequestId, prompt: &str) -> Result<(), Error> {
        self.observe_input(request, prompt, false).await
    }

    pub async fn observe_input(
        &self,
        request: &RequestId,
        prompt: &str,
        has_images: bool,
    ) -> Result<(), Error> {
        if !self
            .binding
            .context()
            .scope()
            .principal()
            .as_str()
            .starts_with("space:")
        {
            self.mark(request, "admitted", "").await?;
            if !Turn::generated_request(request) {
                if candidate(prompt) {
                    self.observe(request, "prompt").await?;
                }
                if has_images {
                    self.observe(request, "image").await?;
                }
            }
        }
        Ok(())
    }

    pub async fn observe_result(
        &self,
        request: &RequestId,
        event: &AgentEvent,
    ) -> Result<(), Error> {
        let Some(name) = completed_tool(event) else {
            return Ok(());
        };
        if name.starts_with("browser_") || name.contains("screenshot") {
            self.observe(request, "browser_visual").await?;
        }
        if name.contains("view_image") || name.contains("ocr") {
            self.observe(request, "local_file_context").await?;
        }
        if matches!(
            name.as_str(),
            "org_sources_read" | "artifacts_read" | "artifacts_read_rows" | "org_captures_recent"
        ) {
            self.observe(request, "document_context").await?;
        }
        Ok(())
    }

    pub async fn grounding(&self, request: &RequestId) -> Result<Option<Value>, Error> {
        let rows = self.sql.run(SqlAccess::Read, "conversation.grounding", &[SqlStatement {
            sql: "SELECT family FROM org_vision_observations WHERE session=$1 AND request=$2 ORDER BY family",
            params: vec![self.binding.session().as_str(), request.as_str()],
        }]).await?;
        let mut observed = Vec::new();
        let (mut prompt, mut image) = (false, false);
        for row in rows.first().ok_or(Error::InvalidRecord)? {
            let [Some(family)] = row.as_slice() else {
                return Err(Error::InvalidRecord);
            };
            match family.as_str() {
                "prompt" => prompt = true,
                "image" => image = true,
                "browser_visual" | "local_file_context" | "document_context" => {
                    observed.push(family)
                }
                _ => return Err(Error::InvalidRecord),
            }
        }
        let trigger = match (prompt, image) {
            (false, false) => return Ok(None),
            (true, false) => "prompt",
            (false, true) => "image",
            (true, true) => "image+prompt",
        };
        Ok(Some(
            json!({"mode":"shadow","request":request,"trigger":trigger,"observed":observed}),
        ))
    }
}
