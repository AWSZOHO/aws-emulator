// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what `DescribeDomainChangeProgress` answers when it resolves to NO
//! change-progress record.
//!
//! RULE: this read resolves a change-progress RECORD, not a domain, so every request that
//! resolves none is refused alike — with the operation's defaulted 400
//! (`smithy_query(query="operation",operation="DescribeDomainChangeProgress")` lists
//! `BaseException` at `httpError 400`, defaulted) carrying AWS's constant sentence, which
//! has no variable part. It is not the missing-resource refusal of a domain: a client telling
//! "this domain has no change in progress" from "this domain does not exist" branches on the
//! 400 against the 404, and a polling loop that reads not-found as a terminal missing
//! resource would abort a domain that exists.
//!
//! The rows span every way a read resolves no record: a name no domain is held under, a
//! domain that was created and never changed, a domain whose change has settled but whose
//! `ChangeId` names another change, and a well-formed `ChangeId` nothing was ever recorded
//! under. The control row is the other half of the rule — a change the domain DID record is
//! reported, so the refusal is about the record and not about the operation.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, router, Answer};

/// The Region every call is signed for.
const REGION: &str = "us-east-1";

/// The whole sentence such a refusal carries: a constant, with no value of the request in
/// it.
const NO_PROGRESS: &str = "No progress information found";

/// A `ChangeId` inside `GUID`'s syntax
/// (`smithy_query(query="shape",shape="GUID")`) that no call of this suite minted.
const UNRECORDED_CHANGE: &str = "11111111-2222-3333-4444-555555555555";

/// `GET /2015-01-01/es/domain/{name}/progress`, with `changeid` when one is named.
async fn progress(router: &MultiServiceRouter, name: &str, change_id: Option<&str>) -> Answer {
    let path = match change_id {
        Some(change_id) => format!("/2015-01-01/es/domain/{name}/progress?changeid={change_id}"),
        None => format!("/2015-01-01/es/domain/{name}/progress"),
    };
    call_in(router, REGION, "GET", &path, None).await
}

/// Create a domain, and answer nothing: these rows care only that it exists.
async fn create(router: &MultiServiceRouter, name: &str) {
    let created = call_in(
        router,
        REGION,
        "POST",
        "/2015-01-01/es/domain",
        Some(&json!({"DomainName": name, "ElasticsearchVersion": "7.10"})),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "creating {name:?} must succeed, got {} {}",
        created.status, created.body
    );
}

/// RULE: every read that resolves to no change-progress record is refused with the 400 and
/// the constant sentence, whichever way it resolves none.
#[tokio::test]
async fn a_read_with_no_progress_record_is_refused_with_the_constant_sentence() {
    let router = router();
    create(&router, "progress-unchanged").await;

    // (case, the domain named, the ChangeId named)
    let rows = [
        ("a name no domain is held under", "progress-no-domain", None),
        (
            "a name no domain is held under, with a ChangeId",
            "progress-no-domain",
            Some(UNRECORDED_CHANGE),
        ),
        (
            "a domain created and never changed",
            "progress-unchanged",
            None,
        ),
        (
            "a domain created and never changed, with a ChangeId",
            "progress-unchanged",
            Some(UNRECORDED_CHANGE),
        ),
    ];

    for (case, name, change_id) in rows {
        let answer = progress(&router, name, change_id).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected 400, got {} {}",
            answer.status, answer.body
        );
        let message = answer.text(case, "/message");
        assert_eq!(
            message, NO_PROGRESS,
            "case {case:?}: expected {NO_PROGRESS:?}, got {message:?}"
        );
        assert!(
            !message.contains(name),
            "case {case:?}: the sentence is a constant and names no request value, got \
             {message:?}"
        );
    }
}

/// The other half of the rule: a change the domain DID record is reported, so the refusal
/// above is about the absent record and not about the operation — and the `ChangeId` the
/// record was minted under still names it while another does not.
#[tokio::test]
async fn a_recorded_change_is_still_reported() {
    let router = router();
    let name = "progress-recorded";
    create(&router, name).await;

    let started = call_in(
        &router,
        REGION,
        "POST",
        "/2015-01-01/es/upgradeDomain",
        Some(&json!({"DomainName": name, "TargetVersion": "OpenSearch_1.3"})),
    )
    .await;
    assert_eq!(
        started.status, 200,
        "starting the upgrade must succeed, got {} {}",
        started.status, started.body
    );
    let change_id = started.text("the started upgrade", "/ChangeProgressDetails/ChangeId");

    for (case, named) in [
        ("the ChangeId the upgrade minted", Some(change_id.as_str())),
        ("no ChangeId at all", None),
    ] {
        let answer = progress(&router, name, named).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200, got {} {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.text(case, "/ChangeProgressStatus/ChangeId"),
            change_id,
            "case {case:?}: expected the recorded change, got {}",
            answer.body
        );
    }

    // And a DIFFERENT, well-formed id against the same domain resolves no record.
    let other = progress(&router, name, Some(UNRECORDED_CHANGE)).await;
    assert_eq!(
        other.status, 400,
        "case \"another ChangeId on a domain that has one\": expected 400, got {} {}",
        other.status, other.body
    );
    assert_eq!(
        other.text("another ChangeId", "/message"),
        NO_PROGRESS,
        "case \"another ChangeId on a domain that has one\": expected {NO_PROGRESS:?}, got {}",
        other.body
    );
}
