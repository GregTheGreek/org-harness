#![cfg(not(target_family = "wasm"))]
#[path = "../../../checks/review-contract.rs"]
mod contract;

#[test]
fn hosted_review_uses_native_gates_and_private_approval_boundaries()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../output/review-contract")
                .join(nanocode::platform::uuid_v4().to_string());
            std::fs::create_dir_all(&root)?;
            let sql = std::sync::Arc::new(nanocode_store_sqlite::Sqlite::open(
                &root.join("review.sqlite"),
                nanocode_store_sqlite::Synchronous::Full,
            )?);
            let result = contract::verify(sql.clone()).await?;
            std::fs::write(
                root.join("result.json"),
                serde_json::to_vec_pretty(&result)?,
            )?;
            sql.close().await?;
            Ok(())
        })
}
