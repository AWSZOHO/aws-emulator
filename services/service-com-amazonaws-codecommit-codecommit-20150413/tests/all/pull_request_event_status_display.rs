// SPDX-License-Identifier: CC0-1.0

//! How a PUBLISHED pull-request event spells the pull request's status.
//!
//! THE RULE UNDER TEST: the `detail` of a `CodeCommit Pull Request State Change` event
//! carries the pull request's state in CodeCommit's DISPLAY form — the first letter
//! capitalised and the rest lower case — not in the upper-case form the modelled
//! `PullRequestStatusEnum` gives an API response and not as a JSON boolean: the status as
//! `Open`/`Closed` and whether the merge has been made as `isMerged` `True`/`False`. So a
//! rule whose pattern pins `detail.pullRequestStatus` to the published form is delivered
//! the events it is written for, and a consumer reads the same two spellings whichever
//! change published the event.
//!
//! The table spans what the rule generalises over: BOTH statuses the model declares, both
//! values the merge flag has, and the kind of change that published the event — a pull
//! request opened, a commit written to its source branch, a reviewer's approval, the status
//! update that closed it, and the merge that closes one by merging it. The harness (this
//! service beside EventBridge and Amazon SQS on one shared engine, a rule scoped to the
//! repository's ARN and an SQS queue behind it) is the one
//! [`crate::pull_request_lifecycle_events`] builds, shared rather than rebuilt.

use serde_json::{json, Value};

use service_com_amazonaws_codecommit_codecommit_20150413::state::pull_request_events::{
    EVENT_PULL_REQUEST_APPROVAL_STATE_CHANGED, EVENT_PULL_REQUEST_CREATED,
    EVENT_PULL_REQUEST_MERGE_STATUS_UPDATED, EVENT_PULL_REQUEST_SOURCE_BRANCH_UPDATED,
    EVENT_PULL_REQUEST_STATUS_CHANGED,
};

use crate::pull_request_lifecycle_events::{
    delivered, emulator, given_pull_request, given_repository, given_target, of_event,
    pull_request_pattern, put_file, Opened, CALLER, REVIEWER, SOURCE,
};
use crate::repository_lifecycle::string_at;
use crate::wire::ok_as;

/// The display form of each status the model's `PullRequestStatusEnum` declares
/// (`smithy_query(query="shape",shape="PullRequestStatusEnum")`: `CLOSED` | `OPEN`), as
/// an event's `detail` spells it, and the two values the merge flag has.
const DISPLAY_OPEN: &str = "Open";
const DISPLAY_CLOSED: &str = "Closed";
const NOT_MERGED: &str = "False";
const MERGED: &str = "True";

/// One row of the table: the change that published the event, the `detail.event` it is
/// published as, and the status and merge flag its `detail` must carry.
struct Row {
    case: &'static str,
    event: &'static str,
    status: &'static str,
    merged: &'static str,
}

/// Assert the two members `row` pins on the one envelope `row` names among `envelopes`.
fn assert_row(envelopes: &[Value], row: &Row) {
    let Row {
        case,
        event,
        status,
        merged,
    } = row;
    let mine = of_event(envelopes, event);
    assert_eq!(
        mine.len(),
        1,
        "case {case:?}: expected exactly one {event} envelope, got {envelopes:?}"
    );
    for (member, expected) in [("pullRequestStatus", status), ("isMerged", merged)] {
        let actual = &mine[0]["detail"][member];
        assert_eq!(
            actual,
            &json!(expected),
            "case {case:?}: expected detail.{member} {expected:?}, got {actual:?}"
        );
    }
}

#[tokio::test]
async fn every_published_pull_request_event_spells_the_status_in_display_form() {
    let router = emulator();
    let repository = "status-display-events";
    let repository_arn = given_repository(&router, repository).await;
    let url = given_target(
        &router,
        "codecommit-status-display",
        &pull_request_pattern(&repository_arn),
    )
    .await;

    let Opened {
        source_tip,
        pull_request_id,
        ..
    } = given_pull_request(&router, repository).await;

    // A commit written to the source branch while the pull request is OPEN.
    put_file(
        &router,
        repository,
        SOURCE,
        Some(&source_tip),
        b"alpha\nbeta\ngamma\n",
    )
    .await;

    // A reviewer's approval, which is a change by someone other than the author.
    let revision_id = string_at(
        &ok_as(
            &router,
            CALLER,
            "GetPullRequest",
            &json!({ "pullRequestId": pull_request_id }),
        )
        .await,
        "/pullRequest/revisionId",
    );
    ok_as(
        &router,
        REVIEWER,
        "UpdatePullRequestApprovalState",
        &json!({
            "pullRequestId": pull_request_id,
            "revisionId": revision_id,
            "approvalState": "APPROVE",
        }),
    )
    .await;

    // The status update that closes it: the other status the model declares.
    let closed = ok_as(
        &router,
        CALLER,
        "UpdatePullRequestStatus",
        &json!({
            "pullRequestId": pull_request_id,
            "pullRequestStatus": "CLOSED",
        }),
    )
    .await;
    let reported = string_at(&closed, "/pullRequest/pullRequestStatus");
    assert_eq!(
        reported, "CLOSED",
        "the API response must carry the modelled enum value, got {reported:?}"
    );

    let rows = [
        Row {
            case: "the pull request was opened",
            event: EVENT_PULL_REQUEST_CREATED,
            status: DISPLAY_OPEN,
            merged: NOT_MERGED,
        },
        Row {
            case: "a commit was written to the source branch",
            event: EVENT_PULL_REQUEST_SOURCE_BRANCH_UPDATED,
            status: DISPLAY_OPEN,
            merged: NOT_MERGED,
        },
        Row {
            case: "a reviewer approved the pull request",
            event: EVENT_PULL_REQUEST_APPROVAL_STATE_CHANGED,
            status: DISPLAY_OPEN,
            merged: NOT_MERGED,
        },
        Row {
            case: "the pull request was closed",
            event: EVENT_PULL_REQUEST_STATUS_CHANGED,
            status: DISPLAY_CLOSED,
            // Closed without being merged, which is what a status update does.
            merged: NOT_MERGED,
        },
    ];

    let envelopes = delivered(&router, &url, rows.len()).await;
    for row in &rows {
        assert_row(&envelopes, row);
    }

    // No delivered event spells the state the way a response does.
    for envelope in &envelopes {
        let status = envelope["detail"]["pullRequestStatus"].clone();
        assert!(
            status == json!(DISPLAY_OPEN) || status == json!(DISPLAY_CLOSED),
            "case \"every delivered envelope\": expected the status in display form, got \
             {status:?} in {envelope}"
        );
        let merged = envelope["detail"]["isMerged"].clone();
        assert!(
            merged == json!(NOT_MERGED) || merged == json!(MERGED),
            "case \"every delivered envelope\": expected the merge flag in display form, \
             got {merged:?} in {envelope}"
        );
    }
    assert_eq!(
        envelopes.len(),
        rows.len(),
        "expected one envelope per recorded change, got {envelopes:?}"
    );
}

/// Both statuses as they are spelled for a consumer, read off the delivered events of one
/// pull request: the same pull request reports `Open` before it is closed and `Closed`
/// after, so the value a rule pins is the one the change itself carries.
#[tokio::test]
async fn the_status_a_change_carries_is_the_status_at_that_change() {
    let router = emulator();
    let repository = "status-at-the-change";
    let repository_arn = given_repository(&router, repository).await;
    let url = given_target(
        &router,
        "codecommit-status-at-the-change",
        &pull_request_pattern(&repository_arn),
    )
    .await;

    let Opened {
        pull_request_id, ..
    } = given_pull_request(&router, repository).await;
    ok_as(
        &router,
        CALLER,
        "UpdatePullRequestStatus",
        &json!({
            "pullRequestId": pull_request_id,
            "pullRequestStatus": "CLOSED",
        }),
    )
    .await;

    let envelopes = delivered(&router, &url, 2).await;
    let statuses: Vec<Value> = [
        EVENT_PULL_REQUEST_CREATED,
        EVENT_PULL_REQUEST_STATUS_CHANGED,
    ]
    .iter()
    .map(|event| {
        let mine = of_event(&envelopes, event);
        assert_eq!(
            mine.len(),
            1,
            "case {event:?}: expected exactly one envelope, got {envelopes:?}"
        );
        mine[0]["detail"]["pullRequestStatus"].clone()
    })
    .collect();
    assert_eq!(
        statuses,
        vec![json!(DISPLAY_OPEN), json!(DISPLAY_CLOSED)],
        "expected the opening event to report the pull request open and the closing event \
         to report it closed, got {statuses:?}"
    );
}

/// The other value the merge flag has: a pull request CLOSED BY A MERGE reports the merge
/// as made, in the same display form.
#[tokio::test]
async fn a_merged_pull_requests_events_report_the_merge_as_made() {
    let router = emulator();
    let repository = "merged-status-display";
    let repository_arn = given_repository(&router, repository).await;
    let url = given_target(
        &router,
        "codecommit-merged-status-display",
        &pull_request_pattern(&repository_arn),
    )
    .await;

    let Opened {
        pull_request_id, ..
    } = given_pull_request(&router, repository).await;
    let merged = ok_as(
        &router,
        CALLER,
        "MergePullRequestByThreeWay",
        &json!({
            "pullRequestId": pull_request_id,
            "repositoryName": repository,
        }),
    )
    .await;
    assert_eq!(
        merged
            .pointer("/pullRequest/pullRequestTargets/0/mergeMetadata/isMerged")
            .cloned()
            .unwrap_or(Value::Null),
        json!(true),
        "the API response must report the merge as a JSON boolean, got {merged}"
    );

    // Opening it, the merge of its target, and the close the merge caused.
    let envelopes = delivered(&router, &url, 3).await;
    let rows = [
        Row {
            case: "the merge of the pull request's target",
            event: EVENT_PULL_REQUEST_MERGE_STATUS_UPDATED,
            status: DISPLAY_CLOSED,
            merged: MERGED,
        },
        Row {
            case: "the close the merge caused",
            event: EVENT_PULL_REQUEST_STATUS_CHANGED,
            status: DISPLAY_CLOSED,
            merged: MERGED,
        },
    ];
    for row in &rows {
        assert_row(&envelopes, row);
    }
}
