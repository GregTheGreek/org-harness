use crate::Error;
pub use org_harness_core::evidence::*;
use std::future::Future;

pub async fn extract<A, F, M, R>(
    attachment: &media::Attachment,
    policy: &media::Policy,
    authorize: A,
    infer: M,
) -> Result<String, Error>
where
    A: Fn() -> F,
    F: Future<Output = Result<(), Error>>,
    M: FnOnce() -> R,
    R: Future<Output = Result<String, Error>>,
{
    let bytes = attachment.decode(policy)?;
    authorize().await?;
    let text = if attachment.mime == media::Format::Text {
        if bytes.len() > policy.text_bytes.get() {
            return Err(Error::BudgetExceeded {
                required: bytes.len(),
                allowed: policy.text_bytes.get(),
            });
        }
        String::from_utf8(bytes).map_err(|_| Error::InvalidRecord)?
    } else {
        drop(bytes);
        let raw = infer().await.map_err(|_| {
            Error::InvalidInput("ephemeral extraction did not complete; content withheld".into())
        })?;
        media::extraction(&raw, policy)?
    };
    authorize().await?;
    Ok(text)
}
