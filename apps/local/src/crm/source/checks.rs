#![cfg(unix)]
use super::*;
use org_harness::crm::source::Transport;
use std::{
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

struct Fixture {
    root: PathBuf,
    reader: Reader,
    calls: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl Fixture {
    fn start(mode: &'static str) -> Result<Self> {
        let root = PathBuf::from("/tmp").join(format!(
            "org-source-{}",
            nanocode_platform::uuid_v4().simple()
        ));
        std::fs::create_dir(&root)?;
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700))?;
        let socket = root.join("reader.sock");
        let listener = UnixListener::bind(&socket)?;
        std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))?;
        let settings: Settings = serde_json::from_value(
            json!({"policy":{"account":"messages","connection_revision":"reader-1","targets":[{"id":"peer","peer":"supergroup","entity_id":"42","company":"company","folder":"Approved"}],"page_items":2,"max_pages":4,"max_age_ms":60000},"socket":socket,"daemon_pid":41,"child_pid":42,"since":"generation-1","owner":"Fixture","expires_at_ms":i64::try_from(nanocode_platform::unix_millis())?+60000,"timeout_ms":2000,"response_bytes":2048}),
        )?;
        let mut settings = settings;
        if mode.starts_with("local_") {
            settings.protocol = Protocol::LocalDaemon;
            settings.child_pid = None;
        }
        let mut reader = Reader::new(settings)?;
        if mode.contains("_media") {
            reader = reader.with_media(media_policy())?;
        }
        let calls = Arc::new(AtomicU64::new(0));
        let count = calls.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let done = stop.clone();
        let worker = std::thread::spawn(move || {
            let mut statuses = 0;
            while !done.load(Ordering::SeqCst) {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                if done.load(Ordering::SeqCst) {
                    break;
                }
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut bytes = Vec::new();
                let mut byte = [0_u8; 1];
                while matches!(stream.read(&mut byte), Ok(1)) {
                    if byte[0] == b'\n' {
                        break;
                    }
                    bytes.push(byte[0]);
                }
                let Ok(request) = serde_json::from_slice::<Value>(&bytes) else {
                    continue;
                };
                let reply = match request["op"].as_str() {
                    Some("status") => {
                        statuses += 1;
                        if mode.starts_with("local_") {
                            json!({"ok":true,"up":true,"allowed":mode!="local_denied","owner":if mode=="local_owner" && statuses>1 {"Other"} else {"Fixture"},"pid":if mode.ends_with("_rebind") && statuses>1 {43} else {41},"since":if mode=="local_generation" && statuses>1 {"generation-2"} else {"generation-1"},"served":1})
                        } else {
                            json!({"ok":true,"up":true,"allowed":mode!="denied","owner":"Fixture","pid":41,"childPid":if mode=="rebind" && statuses>1 {43} else {42},"since":"generation-1"})
                        }
                    }
                    Some("call") => {
                        count.fetch_add(1, Ordering::SeqCst);
                        if mode.starts_with("local_") {
                            assert!(request["write"].is_null());
                            assert!(request["timeoutMs"].is_null());
                            let mut expected = json!([
                                "msg",
                                "read",
                                "--limit",
                                "2",
                                "--offsetId",
                                "0",
                                "--coverage",
                                "--format",
                                "json",
                                "--peer=-10042"
                            ]);
                            if mode == "local_folder" {
                                expected = json!([
                                    "chats",
                                    "folder",
                                    "--format",
                                    "json",
                                    "--folder=Approved"
                                ]);
                            }
                            if mode.contains("_media") {
                                let wire = expected.as_array_mut().unwrap();
                                wire.splice(
                                    7..7,
                                    [
                                        json!("--ephemeralMedia"),
                                        json!(media_request().to_string()),
                                    ],
                                );
                            }
                            assert_eq!(request["args"], expected);
                            let data = json!({"messages":[{"id":9,"date":172810,"out":false,"text":"PRIVATE_BODY","mediaEvidence":{"kind":"link_empty","format":1,"id":"88","url":""}}]});
                            let reply = if mode == "local_wrong_protocol" {
                                json!({"ok":true,"json":data})
                            } else {
                                json!({"ok":true,"exitCode":if mode=="local_exit" {1} else {0},"stdout":if mode=="local_bad_json" {"PRIVATE_BAD_STDOUT".into()} else {data.to_string()}})
                            };
                            let _ = writeln!(stream, "{reply}");
                            continue;
                        }
                        assert_eq!(request["write"], false);
                        assert_eq!(
                            request["args"],
                            if mode == "coverage" {
                                json!([
                                    "msg",
                                    "read",
                                    "-10042",
                                    "--limit",
                                    "2",
                                    "--offset-id",
                                    "0",
                                    "--coverage"
                                ])
                            } else {
                                json!(["msg", "read", "-10042", "--limit", "2", "--offset-id", "0"])
                            }
                        );
                        if mode == "failure" {
                            json!({"ok":false,"error":"PRIVATE_REMOTE_ERROR"})
                        } else {
                            json!({"ok":true,"json":{"messages":[{"id":9,"date":172810,"out":false,"text":"PRIVATE_BODY"}]}})
                        }
                    }
                    _ => panic!("reader attempted a non-read operation"),
                };
                let body = if mode == "oversized" {
                    "x".repeat(2049)
                } else if mode == "malformed" {
                    "not-json".into()
                } else {
                    reply.to_string()
                };
                let _ = writeln!(stream, "{body}");
            }
        });
        Ok(Self {
            root,
            reader,
            calls,
            stop,
            worker: Some(worker),
        })
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = UnixStream::connect(self.root.join("reader.sock"));
        if let Some(worker) = self.worker.take() {
            worker.join().unwrap();
        }
        std::fs::remove_dir_all(&self.root).unwrap();
    }
}
fn args() -> Vec<String> {
    ["msg", "read", "-10042", "--limit", "2", "--offset-id", "0"]
        .map(str::to_owned)
        .to_vec()
}
fn runtime() -> Result<nanocode_executor::Runtime> {
    Ok(nanocode_executor::Builder::new_current_thread()
        .enable_all()
        .build()?)
}
#[test]
fn attached_reader_uses_authenticated_front_and_only_fixed_read_commands() -> Result<()> {
    let fixture = Fixture::start("ok")?;
    runtime()?.block_on(async {
        let result = fixture.reader.request(args()).await?;
        assert_eq!(result["messages"][0]["id"], 9);
        assert_eq!(fixture.calls.load(Ordering::SeqCst), 1);
        for bad in [
            vec!["msg", "send", "-10042", "hello"],
            vec!["restart"],
            vec!["msg", "read", "@guessed"],
            vec!["chats", "folder", "Private"],
        ] {
            assert!(
                fixture
                    .reader
                    .request(bad.into_iter().map(str::to_owned).collect())
                    .await
                    .is_err()
            );
        }
        assert_eq!(fixture.calls.load(Ordering::SeqCst), 1);
        let mut expired = fixture.reader.clone();
        expired.settings.expires_at_ms = 0;
        assert!(expired.request(args()).await.is_err());
        assert_eq!(fixture.calls.load(Ordering::SeqCst), 1);
        Ok(())
    })
}
#[test]
fn reader_denial_rebinding_malformed_failure_and_byte_budget_release_no_data() -> Result<()> {
    for mode in ["denied", "rebind", "failure", "malformed", "oversized"] {
        let fixture = Fixture::start(mode)?;
        runtime()?.block_on(async {
            let error = fixture.reader.request(args()).await.unwrap_err();
            assert!(!error.to_string().contains("PRIVATE"));
            assert_eq!(
                fixture.calls.load(Ordering::SeqCst),
                u64::from(matches!(mode, "rebind" | "failure")),
                "{mode}"
            );
        });
    }
    Ok(())
}
#[test]
fn reader_refuses_non_private_socket_and_changed_binding_before_call() -> Result<()> {
    let fixture = Fixture::start("ok")?;
    std::fs::set_permissions(
        &fixture.reader.settings.socket,
        std::fs::Permissions::from_mode(0o666),
    )?;
    runtime()?.block_on(async {
        assert!(fixture.reader.request(args()).await.is_err());
        let mut policy = fixture.reader.settings.policy.clone();
        policy.connection_revision = org_harness::Revision::new("changed").unwrap();
        assert!(fixture.reader.authorize(&policy).await.is_err());
    });
    assert_eq!(fixture.calls.load(Ordering::SeqCst), 0);
    Ok(())
}

#[test]
fn authenticated_reader_forwards_only_the_explicit_coverage_flag() -> Result<()> {
    let fixture = Fixture::start("coverage")?;
    runtime()?.block_on(async {
        let mut selected = args();
        selected.push("--coverage".into());
        fixture.reader.request(selected).await?;
        let mut unknown = args();
        unknown.push("--unknown".into());
        assert!(fixture.reader.request(unknown).await.is_err());
        assert_eq!(fixture.calls.load(Ordering::SeqCst), 1);
        Ok(())
    })
}

#[test]
fn local_daemon_is_explicit_json_only_and_rechecks_authority() -> Result<()> {
    for mode in [
        "local_ok",
        "local_folder",
        "local_denied",
        "local_rebind",
        "local_generation",
        "local_owner",
        "local_exit",
        "local_bad_json",
        "local_wrong_protocol",
    ] {
        let fixture = Fixture::start(mode)?;
        runtime()?.block_on(async {
            let mut selected = args();
            selected.push("--coverage".into());
            if mode == "local_folder" {
                selected = vec!["chats".into(), "folder".into(), "Approved".into()];
            }
            let result = fixture.reader.request(selected).await;
            if mode == "local_ok" || mode == "local_folder" {
                assert_eq!(
                    result?["messages"][0]["mediaEvidence"]["kind"],
                    "link_empty"
                );
            } else {
                assert!(!result.unwrap_err().to_string().contains("PRIVATE"));
            }
            assert_eq!(
                fixture.calls.load(Ordering::SeqCst),
                u64::from(mode != "local_denied")
            );
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
        })?;
        let mut mixed = fixture.reader.settings.clone();
        mixed.child_pid = std::num::NonZeroU32::new(42);
        assert!(Reader::new(mixed).is_err());
        let mut mixed = fixture.reader.settings.clone();
        mixed.protocol = Protocol::McpChild;
        assert!(Reader::new(mixed).is_err());
    }
    let fixture = Fixture::start("ok")?;
    let mut missing = fixture.reader.settings.clone();
    missing.child_pid = None;
    assert!(Reader::new(missing).is_err());
    Ok(())
}

fn media_policy() -> media::Policy {
    serde_json::from_value(json!({"revision":"media-v1","formats":["image/jpeg"],"file_bytes":1024,"day_bytes":2048,"text_bytes":1024})).unwrap()
}
fn media_request() -> Value {
    json!({"formats":["image/jpeg"],"file_bytes":1024,"budget_bytes":2048,"since":172800,"until":259200})
}
#[test]
fn media_reader_requires_explicit_policy_and_exact_existing_session() -> Result<()> {
    for mode in ["local_media", "local_media_rebind"] {
        let fixture = Fixture::start(mode)?;
        runtime()?.block_on(async {
            let mut selected = args();
            selected.extend([
                "--coverage".into(),
                "--ephemeral-media".into(),
                media_request().to_string(),
            ]);
            for patch in [
                json!({"file_bytes":1025}),
                json!({"formats":["audio/ogg"]}),
                json!({"budget_bytes":2049}),
                json!({"since":172801}),
                json!({"path":"PRIVATE_PATH"}),
            ] {
                let mut req = media_request();
                req.as_object_mut()
                    .unwrap()
                    .extend(patch.as_object().unwrap().clone());
                let mut invalid = selected.clone();
                invalid[9] = req.to_string();
                assert!(fixture.reader.request(invalid).await.is_err());
            }
            assert_eq!(fixture.calls.load(Ordering::SeqCst), 0);
            let result = fixture.reader.request(selected).await;
            assert_eq!(result.is_ok(), mode == "local_media");
            assert_eq!(fixture.calls.load(Ordering::SeqCst), 1);
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
        })?;
    }
    let fixture = Fixture::start("ok")?;
    assert!(fixture.reader.clone().with_media(media_policy()).is_err());
    let fixture = Fixture::start("local_ok")?;
    let mut selected = args();
    selected.extend([
        "--coverage".into(),
        "--ephemeral-media".into(),
        media_request().to_string(),
    ]);
    assert!(fixture.reader.args(&selected).is_err());
    assert_eq!(fixture.calls.load(Ordering::SeqCst), 0);
    Ok(())
}
