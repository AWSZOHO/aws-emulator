// SPDX-License-Identifier: CC0-1.0

//! WHICH of the twelve top-contributors query operations resolve the query's OWNER,
//! asserted operation by operation.
//!
//! THE RULE: an operation of these families answers the missing-owner
//! `ValidationException` (400) exactly when it resolves the monitor or the scope the
//! query hangs off; an operation that resolves no owner has nothing to refuse with —
//! an EMPTY output shape, or a `@required` `status` and no modelled absence — and so
//! SERVES the call with its modelled success whatever the owner identifier is. The
//! partition is a property of each operation, not of a family: the three
//! `GetQueryStatus*` are modelled alike (a `@required` `status`, no
//! `ResourceNotFoundException`, `smithy_query(query="operation")`), yet AWS refuses
//! the two scope-owned ones and serves the monitor-owned one.
//!
//! The table below IS that census, one row per operation, taken from each
//! operation's own `@http` URI. `query_owner_resolution.rs` spans the FORM of the
//! absent identifier over the same interface and asserts the refusal's wording; what
//! is asserted here, and nowhere else, is the partition itself — the whole answer on
//! both sides of it, and the count of operations on each side — so that neither
//! reinstating the owner gate on one of the four that serve nor dropping it from one
//! of the eight that refuse can pass. (That a served status read is not a CONSTANT —
//! a query the store does hold reports the status it reached — is `query_lifecycle.rs`'
//! subject, and is not restated here.)

use std::collections::BTreeSet;

use serde_json::json;

use crate::harness::{client_token, recent_window, targets, Answer, Emulator, REGION};

/// The sentence a query-interface call whose owning MONITOR this store does not hold
/// is refused with: fixed text in full.
const MONITOR_DOES_NOT_EXIST: &str = "Specified monitor does not exist.";

/// The scope counterpart, for the two scope-owned families.
const SCOPE_DOES_NOT_EXIST: &str = "Specified scope does not exist.";

/// The terminal status a top-contributors status read reports for a `queryId` no
/// query of that family is held under (`smithy_query(query="shape",
/// shape="QueryStatus")`: QUEUED | RUNNING | SUCCEEDED | FAILED | CANCELED).
const SUCCEEDED: &str = "SUCCEEDED";

/// A `queryId` of the UUID form these operations require that no start here minted.
const UNMINTED_QUERY_ID: &str = "00000000-0000-4000-9000-ffffffffffff";

/// Which kind of owner an operation's URI names, and so which identifier form an
/// absent one takes and which sentence refusing it reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OwnerKind {
    /// A `monitorName` (`ResourceName`: length 1..255, pattern `^[a-zA-Z0-9_.-]+$`).
    Monitor,
    /// A `scopeId` (the UUID form this service mints).
    Scope,
}

impl OwnerKind {
    /// The sentence an owner of this kind that the store does not hold reads.
    fn missing_owner(self) -> &'static str {
        match self {
            OwnerKind::Monitor => MONITOR_DOES_NOT_EXIST,
            OwnerKind::Scope => SCOPE_DOES_NOT_EXIST,
        }
    }
}

/// What an operation of the census answers for an owner identifier the store cannot
/// resolve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answered {
    /// It resolves the owner: the modelled `ValidationException` (400), worded for the
    /// owner kind.
    MissingOwner,
    /// It resolves no owner and has a `@required` `status` to report: 200 with the
    /// terminal status of work nobody is running.
    ReportedStatus,
    /// It resolves no owner and its output shape is EMPTY: 200 carrying no member.
    EmptyOutput,
}

/// One operation of the three top-contributors families: how it is addressed, and
/// which side of the census it is on.
#[derive(Clone, Copy, Debug)]
struct Operation {
    /// The operation's Smithy name, so a failure names the operation itself.
    name: &'static str,
    /// Its `@http` method.
    method: &'static str,
    /// Its `@http` URI, with `{owner}` for the label naming the monitor or the scope
    /// and `{queryId}` for the query label.
    uri: &'static str,
    /// The owner kind that label carries.
    owner: OwnerKind,
    /// For a `StartQuery*`, a metric of its own family's metric enum
    /// (`smithy_query(query="shape",shape="MonitorMetric")` for the monitor family,
    /// `WorkloadInsightsMetric` for the other two); `None` for the operations whose
    /// request has no body.
    start_metric: Option<&'static str>,
    /// What it answers for an owner the store does not hold.
    answered: Answered,
}

/// THE CENSUS: every operation of the three top-contributors query families, with the
/// answer each gives an owner identifier the store cannot resolve.
const CENSUS: &[Operation] = &[
    Operation {
        name: "StartQueryMonitorTopContributors",
        method: "POST",
        uri: "/monitors/{owner}/topContributorsQueries",
        owner: OwnerKind::Monitor,
        start_metric: Some("ROUND_TRIP_TIME"),
        answered: Answered::MissingOwner,
    },
    Operation {
        name: "GetQueryStatusMonitorTopContributors",
        method: "GET",
        uri: "/monitors/{owner}/topContributorsQueries/{queryId}/status",
        owner: OwnerKind::Monitor,
        start_metric: None,
        answered: Answered::ReportedStatus,
    },
    Operation {
        name: "GetQueryResultsMonitorTopContributors",
        method: "GET",
        uri: "/monitors/{owner}/topContributorsQueries/{queryId}/results",
        owner: OwnerKind::Monitor,
        start_metric: None,
        answered: Answered::MissingOwner,
    },
    Operation {
        name: "StopQueryMonitorTopContributors",
        method: "DELETE",
        uri: "/monitors/{owner}/topContributorsQueries/{queryId}",
        owner: OwnerKind::Monitor,
        start_metric: None,
        answered: Answered::EmptyOutput,
    },
    Operation {
        name: "StartQueryWorkloadInsightsTopContributors",
        method: "POST",
        uri: "/workloadInsights/{owner}/topContributorsQueries",
        owner: OwnerKind::Scope,
        start_metric: Some("TIMEOUTS"),
        answered: Answered::MissingOwner,
    },
    Operation {
        name: "GetQueryStatusWorkloadInsightsTopContributors",
        method: "GET",
        uri: "/workloadInsights/{owner}/topContributorsQueries/{queryId}/status",
        owner: OwnerKind::Scope,
        start_metric: None,
        answered: Answered::MissingOwner,
    },
    Operation {
        name: "GetQueryResultsWorkloadInsightsTopContributors",
        method: "GET",
        uri: "/workloadInsights/{owner}/topContributorsQueries/{queryId}/results",
        owner: OwnerKind::Scope,
        start_metric: None,
        answered: Answered::MissingOwner,
    },
    Operation {
        name: "StopQueryWorkloadInsightsTopContributors",
        method: "DELETE",
        uri: "/workloadInsights/{owner}/topContributorsQueries/{queryId}",
        owner: OwnerKind::Scope,
        start_metric: None,
        answered: Answered::EmptyOutput,
    },
    Operation {
        name: "StartQueryWorkloadInsightsTopContributorsData",
        method: "POST",
        uri: "/workloadInsights/{owner}/topContributorsDataQueries",
        owner: OwnerKind::Scope,
        start_metric: Some("TIMEOUTS"),
        answered: Answered::MissingOwner,
    },
    Operation {
        name: "GetQueryStatusWorkloadInsightsTopContributorsData",
        method: "GET",
        uri: "/workloadInsights/{owner}/topContributorsDataQueries/{queryId}/status",
        owner: OwnerKind::Scope,
        start_metric: None,
        answered: Answered::MissingOwner,
    },
    Operation {
        name: "GetQueryResultsWorkloadInsightsTopContributorsData",
        method: "GET",
        uri: "/workloadInsights/{owner}/topContributorsDataQueries/{queryId}/results",
        owner: OwnerKind::Scope,
        start_metric: None,
        answered: Answered::MissingOwner,
    },
    Operation {
        name: "StopQueryWorkloadInsightsTopContributorsData",
        method: "DELETE",
        uri: "/workloadInsights/{owner}/topContributorsDataQueries/{queryId}",
        owner: OwnerKind::Scope,
        start_metric: None,
        answered: Answered::EmptyOutput,
    },
];

impl Operation {
    /// Dispatch this operation for `owner` and `query_id`.
    async fn call(self, emulator: &Emulator, owner: &str, query_id: &str) -> Answer {
        let uri = self
            .uri
            .replace("{owner}", owner)
            .replace("{queryId}", query_id);
        let body = self.start_metric.map(|metric| {
            let (start, end) = recent_window();
            json!({
                "startTime": start,
                "endTime": end,
                "metricName": metric,
                // Every top-contributors start carries one
                // (`smithy_query(query="shape",shape="DestinationCategory")`).
                "destinationCategory": "UNCLASSIFIED",
            })
        });
        emulator.call(self.method, &uri, body).await
    }
}

/// The refusal side of the census: 400, `ValidationException`, the fixed sentence for
/// the owner kind.
fn assert_missing_owner(case: &str, operation: Operation, answer: &Answer) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.class(),
        "ValidationException",
        "case {case:?}: expected ValidationException, got {:?} with body {}",
        answer.class(),
        answer.body
    );
    assert_eq!(
        answer.sentence(),
        operation.owner.missing_owner(),
        "case {case:?}: expected the fixed sentence {:?}, got {:?}",
        operation.owner.missing_owner(),
        answer.sentence()
    );
}

/// The serving side: the modelled success, and no refusal anywhere in it.
fn assert_served(case: &str, operation: Operation, answer: &Answer) {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: an operation that resolves no owner must serve the call, got {} with \
         body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.class(),
        "",
        "case {case:?}: a served call names no error class, got {:?} with body {}",
        answer.class(),
        answer.body
    );
    assert!(
        !answer.sentence().contains("does not exist"),
        "case {case:?}: a served call carries no missing-owner sentence, got {:?}",
        answer.sentence()
    );
    match operation.answered {
        Answered::ReportedStatus => assert_eq!(
            answer.text("status"),
            SUCCEEDED,
            "case {case:?}: expected the terminal {SUCCEEDED} for work nobody is running, got \
             {:?} with body {}",
            answer.text("status"),
            answer.body
        ),
        Answered::EmptyOutput => assert!(
            answer
                .body
                .as_object()
                .is_none_or(serde_json::Map::is_empty),
            "case {case:?}: the modelled output is empty, got body {}",
            answer.body
        ),
        Answered::MissingOwner => unreachable!("a refusal is not served"),
    }
}

/// Assert `answer` is what `operation`'s row of the census says, and report which side
/// of it the row fell on.
fn assert_census_row(case: &str, operation: Operation, answer: &Answer) -> Answered {
    match operation.answered {
        Answered::MissingOwner => assert_missing_owner(case, operation, answer),
        Answered::ReportedStatus | Answered::EmptyOutput => assert_served(case, operation, answer),
    }
    operation.answered
}

/// Absent owners of each kind, differing along what an identifier of that kind may
/// vary by: the monitor names along the modelled length bounds and the punctuation the
/// pattern allows, the scope ids along their hex and its case.
fn absent_owners(kind: OwnerKind) -> Vec<(&'static str, String)> {
    match kind {
        OwnerKind::Monitor => vec![
            ("a plain name", "census-absent-monitor".to_string()),
            ("the shortest name the model allows", "q".to_string()),
            (
                "every character class the pattern allows",
                "Census.Absent_9-x".to_string(),
            ),
            ("the longest name the model allows", "c".repeat(255)),
        ],
        OwnerKind::Scope => vec![
            (
                "an id of the shape this service mints",
                "00000000-0000-4000-8000-0000000c0de0".to_string(),
            ),
            ("all-f hex", "ffffffff-ffff-4fff-8fff-fffffffffffe".to_string()),
            (
                "the same hex upper-cased",
                "FFFFFFFF-FFFF-4FFF-8FFF-FFFFFFFFFFFD".to_string(),
            ),
        ],
    }
}

/// THE RULE, over every operation of the census and every form of absent owner: each
/// row answers its own side, and the two sides hold the operations the census names.
#[tokio::test]
async fn each_query_operation_answers_the_side_of_the_census_it_is_on() {
    let emulator = Emulator::new();
    // A live scope exists, so a refusal is about the identifier a row names rather
    // than about an empty store.
    let live = emulator
        .create_scope(json!({
            "targets": targets(&[("123456789012", REGION)]),
            "clientToken": client_token(91),
        }))
        .await;
    assert_eq!(
        live.status, 200,
        "the anchor scope must be created, got {} with body {}",
        live.status, live.body
    );
    let live_scope_id = live.text("scopeId");

    let mut refusing: BTreeSet<&'static str> = BTreeSet::new();
    let mut serving: BTreeSet<&'static str> = BTreeSet::new();

    for operation in CENSUS.iter().copied() {
        for (form, owner) in absent_owners(operation.owner) {
            assert_ne!(
                owner, live_scope_id,
                "case {}: the absent-owner table must not name the live scope",
                operation.name
            );
            let case = format!("{}: {form} ({owner:?})", operation.name);
            let answer = operation.call(&emulator, &owner, UNMINTED_QUERY_ID).await;
            match assert_census_row(&case, operation, &answer) {
                Answered::MissingOwner => refusing.insert(operation.name),
                _ => serving.insert(operation.name),
            };
        }
    }

    // The two sides, as the census states them: eight operations resolve the owner,
    // four resolve none.
    assert_eq!(
        refusing.len(),
        8,
        "eight operations resolve the query's owner, got {refusing:?}"
    );
    assert_eq!(
        serving.into_iter().collect::<Vec<&str>>(),
        vec![
            "GetQueryStatusMonitorTopContributors",
            "StopQueryMonitorTopContributors",
            "StopQueryWorkloadInsightsTopContributors",
            "StopQueryWorkloadInsightsTopContributorsData",
        ],
        "exactly these four resolve no owner"
    );
}

/// The boundary of the census, stated as an equality: the four operations that resolve
/// no owner answer the SAME thing whether the owner is one the store holds or one it
/// does not, so nothing about them is decided by resolving it.
#[tokio::test]
async fn the_operations_that_resolve_no_owner_answer_alike_live_and_absent() {
    let emulator = Emulator::new();
    let scope_arn = emulator.scope_for_monitors().await;
    let live_scope_id = scope_arn
        .rsplit('/')
        .next()
        .expect("a scope ARN names its id")
        .to_string();

    let live_monitor = "census-live-monitor";
    let created = emulator
        .create_monitor(json!({
            "monitorName": live_monitor,
            "scopeArn": scope_arn,
            "localResources": [{ "type": "AWS::EC2::VPC", "identifier": "vpc-census-live" }],
            "clientToken": client_token(92),
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "the live monitor must be created, got {} with body {}",
        created.status, created.body
    );

    for operation in CENSUS
        .iter()
        .copied()
        .filter(|operation| operation.answered != Answered::MissingOwner)
    {
        let live_owner = match operation.owner {
            OwnerKind::Monitor => live_monitor.to_string(),
            OwnerKind::Scope => live_scope_id.clone(),
        };
        let absent_owner = match operation.owner {
            OwnerKind::Monitor => "census-absent-monitor".to_string(),
            OwnerKind::Scope => "00000000-0000-4000-8000-0000000c0de0".to_string(),
        };

        let under_live = operation
            .call(&emulator, &live_owner, UNMINTED_QUERY_ID)
            .await;
        let under_absent = operation
            .call(&emulator, &absent_owner, UNMINTED_QUERY_ID)
            .await;
        assert_census_row(
            &format!("{}: a live owner", operation.name),
            operation,
            &under_live,
        );
        assert_census_row(
            &format!("{}: an absent owner", operation.name),
            operation,
            &under_absent,
        );
        assert_eq!(
            (under_live.status, &under_live.body),
            (under_absent.status, &under_absent.body),
            "case {}: the answer must not depend on whether the owner exists, got {} with \
             body {} for the live owner and {} with body {} for the absent one",
            operation.name,
            under_live.status,
            under_live.body,
            under_absent.status,
            under_absent.body
        );
    }
}
