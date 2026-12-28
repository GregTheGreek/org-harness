#![cfg(not(target_family = "wasm"))]
#[path = "support/history.rs"]
mod history;

#[test]
fn scoped_native_history_preserves_membership_and_approval_boundaries()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../output/history")
                .join(nanocode::platform::uuid_v4().to_string());
            std::fs::create_dir_all(&root)?;
            let sql = std::sync::Arc::new(nanocode_store_sqlite::Sqlite::open(
                &root.join("history.sqlite"),
                nanocode_store_sqlite::Synchronous::Full,
            )?);
            let result = history::verify(sql.clone()).await?;
            std::fs::write(
                root.join("result.json"),
                serde_json::to_vec_pretty(&result)?,
            )?;
            sql.close().await?;
            Ok(())
        })
}

#[test]
fn portable_review_reads_only_the_source_conversation_without_publication()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../output/history-review")
                .join(nanocode::platform::uuid_v4().to_string());
            std::fs::create_dir_all(&root)?;
            let sql = std::sync::Arc::new(nanocode_store_sqlite::Sqlite::open(
                &root.join("review.sqlite"),
                nanocode_store_sqlite::Synchronous::Full,
            )?);
            let result = history::verify_review(sql.clone()).await?;
            std::fs::write(
                root.join("result.json"),
                serde_json::to_vec_pretty(&result)?,
            )?;
            sql.close().await?;
            Ok(())
        })
}
