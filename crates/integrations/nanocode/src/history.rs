use nanocode::{
    gates::{AntigravityExtract, CodexExtract, Messages, log::Block},
    pi::PiModelResponse,
};
use org_harness_core::Error;
use org_harness_runtime::history::export::TextProjection;

pub fn projection(provider: &str) -> Result<Box<dyn TextProjection>, Error> {
    match provider {
        "claude" => Ok(Box::new(Messages::new(vec![]))),
        "codex" => Ok(Box::new(CodexExtract::new(false, vec![]))),
        "antigravity" => Ok(Box::new(AntigravityExtract::new(vec![]))),
        "pi" => Ok(Box::new(PiText)),
        _ => Err(Error::InvalidInput(
            "unsupported conversation format".into(),
        )),
    }
}

struct PiText;
impl TextProjection for PiText {
    fn text(&self, block: &Block) -> Option<String> {
        let Block::Native(bytes) = block else {
            return None;
        };
        let response: PiModelResponse = serde_json::from_slice(bytes).ok()?;
        let text = response.text();
        (!text.is_empty()).then_some(text)
    }
}
