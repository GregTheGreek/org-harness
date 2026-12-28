use super::*;
use nanocode_store_sqlite::{Sqlite, Synchronous};
use remorse::{
    AccountId, MemoryId, PrincipalId, RequestId,
    memory::*,
    organization::OrganizationStore,
    records::{Command, RecordStore},
};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    id: String,
    title: String,
    path: PathBuf,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Import {
    sources: Vec<File>,
    memories: Vec<File>,
}

pub fn run(root: &Path, member: &str, manifest: &Path) -> Result<()> {
    let policy: crate::service::Policy = serde_json::from_slice(&std::fs::read(
        root.join(crate::service::files(root)?.config),
    )?)?;
    let bytes = policy.workspace_bytes.get();
    let import: Import = serde_json::from_str(&read(manifest, bytes)?)?;
    let sources = import
        .sources
        .into_iter()
        .map(|file| read(&file.path, bytes).map(|body| (file, body)))
        .collect::<Result<Vec<_>>>()?;
    let memories = import
        .memories
        .into_iter()
        .map(|file| read(&file.path, bytes).map(|body| (file, body)))
        .collect::<Result<Vec<_>>>()?;
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(crate::service::files(root)?.lock))?;
    lock.try_lock()
        .map_err(|_| "stop the server before importing private CRM context")?;
    let member = PrincipalId::new(member)?;
    nanocode_executor::Builder::new_current_thread().enable_all().build()?.block_on(async {
        let sql=Arc::new(Sqlite::open(&root.join(crate::service::files(root)?.database),Synchronous::Full)?);
        let directory=OrganizationStore::open(sql.clone(),policy.scope,policy.workspace_bytes).await?;
        let access=directory.load().await?.access(&member)?;
        let scope=access.scope().clone();
        let records=RecordStore::open(sql.clone(),scope.clone(),AccountId::new("local-imports")?,policy.workspace_bytes).await?;
        let memory=MemoryStore::open(sql.clone()).await?.scoped(access);
        for (file,body) in &sources {
            let mut state=records.load().await?;
            if let Some(old)=state.sources.get(&file.id) {
                if &old.content==body && old.title==file.title {continue;}
                return Err("an imported source ID already has different content; review edits in Sources, not a blind re-import".into());
            }
            state.apply(Command::Import { id:file.id.clone(),title:file.title.clone(),content:body.clone() },i64::try_from(nanocode_platform::unix_millis())?)?;
            records.save(&state).await?;
        }
        for (file,body) in &memories {
            let id=MemoryId::new(&file.id)?;
            let space=MemorySpace::personal(&scope);
            match memory.read(&space,&id).await {
                Ok(old) if old.note()?.document==*body && old.note()?.title==file.title=>continue,
                Ok(_)=>return Err("an imported memory ID already differs; review a correction in Memory, not a blind overwrite".into()),
                Err(Error::NotFound)=>(), Err(error)=>return Err(error.into()),
            }
            let hash=crm::digest(body)?;
            memory.commit(&MemoryMutation { space,id,request:RequestId::new(format!("import-{}-{hash}",file.id))?,expected:None,at_ms:i64::try_from(nanocode_platform::unix_millis())?,replacement:NoteState::Active {note:Note { title:file.title.clone(),summary:"User-selected historical reference; mutable facts require current verification".into(),document:body.clone(),kind:MemoryKind::Reference,provenance:Provenance::MemberReview { principal:member.clone(),request:RequestId::new(format!("import-{hash}"))?,evidence:format!("Explicit local file import; body digest {hash}"),uncertainty:"Historical content retained verbatim; import does not validate current truth or grant operational authority".into() }}} }).await?;
        }
        sql.close().await?;
        writeln!(std::io::stdout(),"{}",json!({"private_sources":sources.len(),"personal_memories":memories.len(),"network_calls":0,"shared_publications":0,"partial_import_recovery":"Same manifest is idempotent; conflicting IDs require explicit review"}))?;
        Ok(())
    })
}
fn read(path: &Path, bytes: usize) -> Result<String> {
    let mut content = String::new();
    std::fs::File::open(path)?
        .take(
            u64::try_from(bytes)?
                .checked_add(1)
                .ok_or("file limit overflow")?,
        )
        .read_to_string(&mut content)?;
    if content.len() > bytes {
        return Err("import exceeds the workspace byte policy".into());
    }
    Ok(content)
}
