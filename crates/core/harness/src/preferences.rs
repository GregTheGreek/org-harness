use crate::{Error, Scope, memory::*};
use std::num::NonZeroUsize;

pub fn fingerprint(scope: &Scope, records: &[MemoryRecord]) -> Result<String, Error> {
    if records.windows(2).any(|pair| pair[0].id >= pair[1].id) {
        return Err(Error::InvalidRecord);
    }
    for record in records {
        record.validate()?;
        if record.space != MemorySpace::personal(scope)
            || record.note()?.kind != MemoryKind::Preference
        {
            return Err(Error::AccessDenied);
        }
    }
    Ok(nanocode_digest::blake3(&serde_json::to_vec(records)?)
        .to_hex()
        .to_string())
}

pub async fn load(
    memory: &ScopedMemory,
    max_bytes: NonZeroUsize,
) -> Result<Vec<MemoryRecord>, Error> {
    memory.preferences(max_bytes).await
}
