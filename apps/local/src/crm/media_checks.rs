use super::*;
pub(super) fn media_policy() -> crm::day::media::Policy {
    serde_json::from_value(json!({"revision":"media-v1","formats":["image/jpeg","image/png","audio/ogg","application/pdf","text/plain"],"file_bytes":4096,"day_bytes":8192,"text_bytes":4096})).unwrap()
}
pub(super) fn attachment(mode: &str) -> Value {
    let (kind, mime, data) = match mode {
        "attachment_voice" => (
            "voice",
            "audio/ogg",
            "T2dnUwBPcHVzSGVhZFBSSVZBVEVfQVVESU9fQ0FOQVJZ",
        ),
        "attachment_pdf" => (
            "file",
            "application/pdf",
            "JVBERi0xLjcKUFJJVkFURV9ET0NVTUVOVF9DQU5BUlkKJSVFT0Y=",
        ),
        "attachment_text" => ("file", "text/plain", "UFJJVkFURV9GSUxFX1RFWFRfQ0FOQVJZ"),
        _ => ("photo", "image/jpeg", "/9j/2Q=="),
    };
    let bytes = match mode {
        "attachment_voice" => 33,
        "attachment_pdf" => 38,
        "attachment_text" => 24,
        _ => 4,
    };
    let mut value = json!({"format":1,"kind":"attachment","id":"88","media_kind":kind,"mime":mime,"bytes":bytes,"data":data});
    match mode {
        "attachment_oversize" => value["bytes"] = 4097.into(),
        "attachment_unknown" => value["mime"] = "application/zip".into(),
        "attachment_truncated" => value["data"] = "PRIVATE_MEDIA_BAD_DATA".into(),
        "attachment_extra" => value["private_url"] = "PRIVATE_MEDIA_URL".into(),
        _ => (),
    }
    value
}
#[test]
fn attachments_are_two_read_ephemeral_extractions_then_private_screened_summary() -> Result {
    runtime()?.block_on(async {
        for mode in [
            "attachment_photo",
            "attachment_voice",
            "attachment_pdf",
            "attachment_text",
        ] {
            let (sql, service, provider) = setup().await?;
            let reader = Arc::new(SourceProvider::new());
            reader.mode.set(mode.into());
            let model = Arc::new(SemanticModel::new());
            let mut policy = semantic_policy();
            policy.backend = "antigravity".into();
            policy.model = "gemini-fixture".into();
            let service = service
                .with_sources(source_policy(), reader.clone())?
                .with_semantic(policy, model.clone())?
                .with_media(media_policy())?;
            let request = collection(&service, mode).await?;
            let value = service.collect_day(request.clone()).await?;
            assert_eq!(value["complete_day"], true);
            assert!(!value.to_string().contains("PRIVATE_"));
            assert_eq!(model.calls.load(Ordering::SeqCst), 1);
            assert_eq!(
                model.extracts.load(Ordering::SeqCst),
                u64::from(mode != "attachment_text")
            );
            let receipt = service.store.semantic(&request.id).await?;
            assert_eq!(receipt.format, 4);
            assert_eq!(
                receipt.day.as_ref().unwrap().extraction,
                Some(media_policy())
            );
            let calls = reader.calls.load(Ordering::SeqCst);
            assert!(calls >= 8);
            assert_eq!(service.collect_day(request.clone()).await?, value);
            assert_eq!(model.calls.load(Ordering::SeqCst), 1);
            assert_eq!(provider.writes.load(Ordering::SeqCst), 0);
            use nanocode_durability_core::{Sql, SqlAccess, SqlStatement};
            for table in ["org_crm_semantic", "org_crm_sources", "org_crm_runs"] {
                let query = match table {
                    "org_crm_semantic" => "SELECT record FROM org_crm_semantic",
                    "org_crm_sources" => "SELECT record FROM org_crm_sources",
                    _ => "SELECT record FROM org_crm_runs",
                };
                let rows = sql
                    .run(
                        SqlAccess::Read,
                        "media-privacy",
                        &[SqlStatement {
                            sql: query,
                            params: vec![],
                        }],
                    )
                    .await?;
                assert!(!format!("{rows:?}").contains("PRIVATE_"));
                assert!(!format!("{rows:?}").contains(attachment(mode)["data"].as_str().unwrap()));
            }
            reader.revoked.store(true, Ordering::SeqCst);
            assert!(service.semantic_read(&request.id).await.is_err());
            sql.close().await?;
        }
        Ok(())
    })
}
#[test]
fn unsupported_changed_denied_and_partial_extractions_never_create_receipts() -> Result {
    runtime()?.block_on(async {
        for (source_mode, model_mode, extracts, summaries) in [
            ("attachment_drift", "", 0, 0),
            ("attachment_oversize", "", 0, 0),
            ("attachment_unknown", "", 0, 0),
            ("attachment_truncated", "", 0, 0),
            ("attachment_extra", "", 0, 0),
            ("attachment_photo", "media_denied", 0, 0),
            ("attachment_photo", "extract_partial", 1, 0),
            ("attachment_photo", "extract_error", 1, 0),
            ("attachment_photo", "extract_revoke", 1, 0),
            ("attachment_photo", "copy_extracted", 1, 1),
        ] {
            let (sql, service, provider) = setup().await?;
            let reader = Arc::new(SourceProvider::new());
            reader.mode.set(source_mode.into());
            let model = Arc::new(SemanticModel::new());
            model.mode.set(model_mode.into());
            let mut policy = semantic_policy();
            policy.backend = "antigravity".into();
            let service = service
                .with_sources(source_policy(), reader)?
                .with_semantic(policy, model.clone())?
                .with_media(media_policy())?;
            let request = collection(&service, "rejected-media").await?;
            let error = service.collect_day(request.clone()).await.unwrap_err();
            assert!(!error.to_string().contains("PRIVATE_"));
            assert_eq!(
                model.extracts.load(Ordering::SeqCst),
                extracts,
                "{source_mode}/{model_mode}"
            );
            assert_eq!(
                model.calls.load(Ordering::SeqCst),
                summaries,
                "{source_mode}/{model_mode}"
            );
            assert!(matches!(
                service.store.semantic(&request.id).await,
                Err(Error::NotFound)
            ));
            assert_eq!(provider.writes.load(Ordering::SeqCst), 0);
            sql.close().await?;
        }
        Ok(())
    })
}
