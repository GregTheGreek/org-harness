use org_harness::{evidence::*, *};
fn reader() -> SourceReader<String> {
    SourceReader::new(
        AccountId::new("account").unwrap(),
        Revision::new("v1").unwrap(),
    )
}
fn page(cursor: Option<&str>, next: Option<&str>, records: &[&str]) -> SourcePage<String> {
    SourcePage {
        account: AccountId::new("account").unwrap(),
        binding_revision: Revision::new("v1").unwrap(),
        requested_cursor: cursor.map(str::to_owned),
        observed_at_ms: 100,
        result: PageResult::Available {
            records: records.iter().map(|v| (*v).into()).collect(),
            next: next.map(str::to_owned),
        },
    }
}

#[test]
fn a_partial_page_cannot_claim_complete_source_coverage() {
    let mut read = reader();
    read.accept(page(None, Some("second"), &["one"])).unwrap();
    assert!(read.completed().is_err());
    read.accept(page(Some("second"), None, &["two"])).unwrap();
    assert_eq!(read.completed().unwrap().0, ["one", "two"]);
}
#[test]
fn source_failure_is_not_an_empty_success() {
    let mut read = reader();
    let mut failure = page(None, None, &[]);
    failure.result = PageResult::Unavailable {
        kind: SourceFailure::Authentication,
        repair: "Reconnect the authorized account".into(),
    };
    read.accept(failure).unwrap();
    assert!(read.completed().is_err());
    assert!(matches!(read.coverage(), SourceCoverage::Incomplete { .. }));
    let mut empty = reader();
    empty.accept(page(None, None, &[])).unwrap();
    assert!(empty.completed().unwrap().0.is_empty());
}
#[test]
fn failed_later_page_preserves_observations_without_advancing_success() {
    let mut read = reader();
    read.accept(page(None, Some("second"), &["one"])).unwrap();
    let mut failure = page(Some("second"), None, &[]);
    failure.result = PageResult::Unavailable {
        kind: SourceFailure::RateLimit,
        repair: "Retry under caller policy".into(),
    };
    read.accept(failure).unwrap();
    match read.coverage() {
        SourceCoverage::Incomplete { records, next, .. } => {
            assert_eq!(records, ["one"]);
            assert_eq!(next.as_deref(), Some("second"));
        }
        _ => panic!("must remain incomplete"),
    };
    assert!(read.completed().is_err());
}
#[test]
fn wrong_account_binding_cursor_and_pagination_cycles_are_rejected() {
    let mut read = reader();
    let mut wrong = page(None, None, &[]);
    wrong.account = AccountId::new("other").unwrap();
    assert!(read.accept(wrong).is_err());
    let mut wrong = page(None, None, &[]);
    wrong.binding_revision = Revision::new("v2").unwrap();
    assert!(read.accept(wrong).is_err());
    assert!(read.accept(page(Some("unexpected"), None, &[])).is_err());
    read.accept(page(None, Some("second"), &["one"])).unwrap();
    assert!(
        read.accept(page(Some("second"), Some("second"), &["two"]))
            .is_err()
    );
    read.accept(page(Some("second"), Some("third"), &["two"]))
        .unwrap();
    assert!(
        read.accept(page(Some("third"), Some("second"), &[]))
            .is_err()
    );
}
