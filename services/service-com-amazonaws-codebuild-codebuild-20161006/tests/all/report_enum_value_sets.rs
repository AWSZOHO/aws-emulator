// SPDX-License-Identifier: CC0-1.0

//! Which values CodeBuild's enumerated members take, and how it words a refusal of one
//! outside them — driven end to end over the wire the router serves: `POST /` with
//! `X-Amz-Target: CodeBuild_20161006.<Operation>` on awsJson1_1.
//!
//! Two rules are under test.
//!
//! * The value set a refusal LISTS is the set the member ACCEPTS. For most enumerated types
//!   of this service that is the set the model snapshot declares; for the report subsystem's
//!   two it is wider, because the live service takes a kind of report group and a state of a
//!   report run the snapshot does not declare
//!   (`crate::service::published_enum_sets` carries which). Both halves move together: a
//!   create naming such a kind stores a report group of it, a listing filtering on such a
//!   state answers the runs that are in it — an empty page where none is — and a refusal of a
//!   value outside the set advertises every value that IS taken.
//! * WHICH sentence an enumerated member's refusal carries is decided by the enumerated TYPE
//!   the member targets: the states a build reaches are refused by naming the batch-build
//!   filter and quoting the value back, an artifact's namespace by naming that kind of value
//!   and nothing of the request, and a type this service words no sentence of keeps the
//!   shared constraint envelope naming the member, quoting the value and listing the set.
//!
//! The rows of each table differ along what its rule generalises over — the member and the
//! operation carrying the type, every value the live set holds, and the forms an unaccepted
//! value takes (a value only the wrong case away from an accepted one, a token of the right
//! shape, the empty string, one with a trailing space) — and each test's control shows what
//! the rule does NOT refuse.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::project_build_lifecycle::{call, create_project, emulator, error_type};
use super::report_group_lifecycle::create_report_group_body;

/// Every kind of report group this service accepts: the two the model snapshot declares
/// (`smithy_query(query="shape",shape="ReportType")`: TEST | CODE_COVERAGE) and the software
/// bill of materials the live service takes beyond it, which its own refusal of a kind outside
/// the set advertises.
const ACCEPTED_REPORT_TYPES: [&str; 3] = ["TEST", "CODE_COVERAGE", "SBOM"];

/// Every state of a report run this service filters by: the five the model snapshot declares
/// (`smithy_query(query="shape",shape="ReportStatusType")`: GENERATING | SUCCEEDED | FAILED |
/// INCOMPLETE | DELETING) and the state a run that produced its results ends in, which the
/// live service takes beyond them and advertises the same way.
const ACCEPTED_REPORT_STATUSES: [&str; 6] = [
    "GENERATING",
    "SUCCEEDED",
    "FAILED",
    "INCOMPLETE",
    "DELETING",
    "COMPLETE",
];

/// The forms a value outside an enumerated set takes: an accepted value only the case away,
/// a token of the right shape, the empty string, and one with a trailing space.
fn unaccepted_forms(accepted: &str) -> [String; 4] {
    [
        accepted.to_lowercase(),
        "BOGUS".to_string(),
        String::new(),
        format!("{accepted} "),
    ]
}

/// The whole constraint envelope for one value refused at `member` against `set`: the clause
/// the framework words for an enumerated member, as every refusal of this service that keeps
/// the envelope states it.
fn enum_envelope(member: &str, submitted: &str, set: &str) -> String {
    format!(
        "1 validation error detected: Value '{submitted}' at '{member}' failed to satisfy \
         constraint: Member must satisfy enum value set: [{set}]"
    )
}

/// Call `operation`, assert it was refused with HTTP 400 `InvalidInputException`, and hand
/// back the sentence it stated.
async fn invalid_input(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: Value,
) -> String {
    let (status, answer) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400 from {operation}, got {status} with {answer}"
    );
    assert_eq!(
        error_type(&answer),
        "InvalidInputException",
        "case {case:?}: expected InvalidInputException from {operation}, got {answer}"
    );
    answer["message"].as_str().unwrap_or_default().to_string()
}

/// Create the report group `name` of `report_type` over the wire, and hand back the status
/// and body the service answered with.
async fn create_report_group(
    router: &MultiServiceRouter,
    name: &str,
    report_type: &str,
) -> (u16, Value) {
    call(
        router,
        "CreateReportGroup",
        create_report_group_body(name, report_type, json!({"exportConfigType": "NO_EXPORT"}), None),
    )
    .await
}

/// RULE: a report group is created of every kind CodeBuild accepts — including the one the
/// model snapshot does not declare — and the stored record reports that kind back; a kind
/// outside the accepted set is refused with 400 `InvalidInputException` stating the whole
/// accepted set.
///
/// The rows span every accepted kind, each crossed with the forms an unaccepted value takes.
#[tokio::test]
async fn a_report_group_is_created_of_every_accepted_kind() {
    let router = emulator();

    for report_type in ACCEPTED_REPORT_TYPES {
        let name = format!("accepted-{}", report_type.to_lowercase());
        let (status, created) = create_report_group(&router, &name, report_type).await;
        assert_eq!(
            status, 200,
            "case {report_type:?}: an accepted kind must be created, got {status} with {created}"
        );
        assert_eq!(
            created["reportGroup"]["type"],
            json!(report_type),
            "case {report_type:?}: the create must report the kind it was given, got {created}"
        );

        // The round trip: the stored record reports the same kind to a later reader.
        let arn = created["reportGroup"]["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {report_type:?}: the create must mint an ARN"))
            .to_string();
        let (status, read) = call(
            &router,
            "BatchGetReportGroups",
            json!({"reportGroupArns": [arn]}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {report_type:?}: BatchGetReportGroups expected 200, got {status} with {read}"
        );
        assert_eq!(
            read["reportGroups"][0]["type"],
            json!(report_type),
            "case {report_type:?}: the stored report group must carry the kind, got {read}"
        );
    }

    // A kind outside the accepted set is refused, and the refusal advertises every kind the
    // service does accept — the set a client reads to pick a usable one.
    let set = "SBOM, TEST, CODE_COVERAGE";
    for accepted in ACCEPTED_REPORT_TYPES {
        for submitted in unaccepted_forms(accepted) {
            let case = format!("CreateReportGroup with type {submitted:?}");
            let stated = invalid_input(
                &router,
                &case,
                "CreateReportGroup",
                create_report_group_body(
                    "refused-kind",
                    &submitted,
                    json!({"exportConfigType": "NO_EXPORT"}),
                    None,
                ),
            )
            .await;
            assert_eq!(
                stated,
                enum_envelope("type", &submitted, set),
                "case {case:?}: expected the accepted set stated, got {stated:?}"
            );
        }
    }

    // The control: nothing was stored under the name the refused creates asked for.
    let (status, read) = call(
        &router,
        "BatchGetReportGroups",
        json!({"reportGroupArns": [super::project_build_lifecycle::expected_arn(
            "report-group/refused-kind"
        )]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "BatchGetReportGroups after the refusals: expected 200, got {status} with {read}"
    );
    assert_eq!(
        read["reportGroups"].as_array().map(Vec::len),
        Some(0),
        "a refused create must store no report group, got {read}"
    );
}

/// RULE: a report listing filters on every state CodeBuild accepts — including the one the
/// model snapshot does not declare — answering the runs that are in it, which for a group
/// holding none is an empty `reports` list; a state outside the accepted set is refused with
/// 400 `InvalidInputException` stating the whole accepted set.
///
/// The rows span every accepted state, the forms an unaccepted value takes, and both
/// operations whose input carries the filter.
#[tokio::test]
async fn a_report_listing_filters_on_every_accepted_state() {
    let router = emulator();
    let (status, created) = create_report_group(&router, "filtered-runs", "TEST").await;
    assert_eq!(
        status, 200,
        "CreateReportGroup: expected 200, got {status} with {created}"
    );
    let group_arn = created["reportGroup"]["arn"]
        .as_str()
        .expect("the create must mint an ARN")
        .to_string();

    for state in ACCEPTED_REPORT_STATUSES {
        let (status, listed) = call(
            &router,
            "ListReportsForReportGroup",
            json!({"reportGroupArn": group_arn, "filter": {"status": state}}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {state:?}: an accepted state must be served, got {status} with {listed}"
        );
        assert_eq!(
            listed["reports"].as_array().map(Vec::len),
            Some(0),
            "case {state:?}: a group holding no run in that state answers an empty page, got \
             {listed}"
        );
    }

    let set = "SUCCEEDED, DELETING, GENERATING, COMPLETE, FAILED, INCOMPLETE";
    for accepted in ACCEPTED_REPORT_STATUSES {
        for submitted in unaccepted_forms(accepted) {
            let case = format!("ListReportsForReportGroup with filter.status {submitted:?}");
            let stated = invalid_input(
                &router,
                &case,
                "ListReportsForReportGroup",
                json!({"reportGroupArn": group_arn, "filter": {"status": submitted}}),
            )
            .await;
            assert_eq!(
                stated,
                enum_envelope("filter.status", &submitted, set),
                "case {case:?}: expected the accepted set stated, got {stated:?}"
            );

            // The account-wide listing carries the same filter, so it is refused alike.
            let case = format!("ListReports with filter.status {submitted:?}");
            let stated = invalid_input(
                &router,
                &case,
                "ListReports",
                json!({"filter": {"status": submitted}}),
            )
            .await;
            assert_eq!(
                stated,
                enum_envelope("filter.status", &submitted, set),
                "case {case:?}: expected the accepted set stated, got {stated:?}"
            );
        }
    }

    // The control: an accepted state is no bad request to the account-wide listing either —
    // whatever that listing goes on to answer, it is not refused as invalid input.
    for state in ACCEPTED_REPORT_STATUSES {
        let (status, answer) = call(&router, "ListReports", json!({"filter": {"status": state}}))
            .await;
        assert_ne!(
            status, 400,
            "case {state:?}: an accepted state must not be refused as input, got {answer}"
        );
    }
}

/// RULE: a batch-build listing asked to filter on a state no build reaches is refused with
/// 400 `InvalidInputException` worded `Invalid build batch filter status type: <value>` — the
/// prefix is fixed and names that filter, and the trailing token is the value taken from the
/// request exactly as sent — while the report listing beside it, whose filter spells its own
/// member the same way over a different type, keeps the shared constraint envelope.
///
/// The rows span both operations that carry a build-batch filter, crossed with every state a
/// build DOES reach only the case away, a token of the right shape, the empty string and one
/// with a trailing space.
#[tokio::test]
async fn a_batch_build_filter_state_is_refused_in_codebuilds_own_words() {
    let router = emulator();
    create_project(&router, "batch-filter-proj", json!({})).await;

    // Every state a build reaches (`smithy_query(query="shape",shape="StatusType")`), which
    // is what a batch build's filter takes.
    let build_states = [
        "SUCCEEDED",
        "FAILED",
        "FAULT",
        "TIMED_OUT",
        "IN_PROGRESS",
        "STOPPED",
    ];

    for accepted in build_states {
        for submitted in unaccepted_forms(accepted) {
            for (operation, base) in [
                ("ListBuildBatches", json!({})),
                (
                    "ListBuildBatchesForProject",
                    json!({"projectName": "batch-filter-proj"}),
                ),
            ] {
                let mut body = base;
                if let Value::Object(members) = &mut body {
                    members.insert("filter".to_string(), json!({"status": submitted}));
                }
                let case = format!("{operation} with filter.status {submitted:?}");
                let stated = invalid_input(&router, &case, operation, body).await;
                assert_eq!(
                    stated,
                    format!("Invalid build batch filter status type: {submitted}"),
                    "case {case:?}: expected CodeBuild's batch-filter sentence, got {stated:?}"
                );
                assert!(
                    !stated.contains("constraint"),
                    "case {case:?}: the sentence must state no constraint, got {stated:?}"
                );
            }
        }
    }

    // The control: every state a build reaches is served, as an absent filter is.
    for body in [json!({}), json!({"filter": {"status": "SUCCEEDED"}})] {
        let (status, answer) = call(&router, "ListBuildBatches", body.clone()).await;
        assert_eq!(
            status, 200,
            "case {body}: an accepted filter must be served, got {status} with {answer}"
        );
    }
}

/// RULE: an artifact destination given a namespace outside the enumerated type it targets is
/// refused with 400 `InvalidInputException` worded `Invalid type provided: Artifact namespace
/// type` — wholly fixed text that quotes neither the rejected value, the member path nor the
/// permitted set — wherever a destination is configured or overridden.
///
/// The rows span the members the model types with that namespace: the destination a project
/// is created with, the one a build overrides it with, and a secondary destination beside
/// them; crossed with the forms an unaccepted value takes.
#[tokio::test]
async fn an_artifact_namespace_is_refused_in_codebuilds_own_words() {
    let router = emulator();
    create_project(&router, "namespace-proj", json!({})).await;

    let expected = "Invalid type provided: Artifact namespace type";
    for accepted in ["NONE", "BUILD_ID"] {
        for submitted in unaccepted_forms(accepted) {
            // (case, operation, the request carrying the namespace)
            let rows: [(&str, &str, Value); 3] = [
                (
                    "the destination a project is created with",
                    "CreateProject",
                    super::project_build_lifecycle::create_project_body(
                        "namespace-create",
                        json!({"artifacts": {"type": "S3", "location": "a-bucket",
                               "namespaceType": submitted}}),
                    ),
                ),
                (
                    "the destination a build overrides",
                    "StartBuild",
                    json!({
                        "projectName": "namespace-proj",
                        "artifactsOverride": {"type": "S3", "location": "a-bucket",
                                              "namespaceType": submitted},
                    }),
                ),
                (
                    "a secondary destination a build overrides",
                    "StartBuild",
                    json!({
                        "projectName": "namespace-proj",
                        "secondaryArtifactsOverride": [{"type": "S3", "location": "a-bucket",
                                                        "artifactIdentifier": "second",
                                                        "namespaceType": submitted}],
                    }),
                ),
            ];
            for (case, operation, body) in rows {
                let case = format!("{case} with namespaceType {submitted:?}");
                let stated = invalid_input(&router, &case, operation, body).await;
                assert_eq!(
                    stated, expected,
                    "case {case:?}: expected CodeBuild's namespace sentence, got {stated:?}"
                );
            }
        }
    }

    // The control: a namespace the type declares is served, and the project it was configured
    // on reads back carrying it.
    create_project(
        &router,
        "namespace-accepted",
        json!({"artifacts": {"type": "S3", "location": "a-bucket", "namespaceType": "BUILD_ID"}}),
    )
    .await;
    let (status, read) = call(
        &router,
        "BatchGetProjects",
        json!({"names": ["namespace-accepted"]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "BatchGetProjects: expected 200, got {status} with {read}"
    );
    assert_eq!(
        read["projects"][0]["artifacts"]["namespaceType"],
        json!("BUILD_ID"),
        "an accepted namespace must be stored, got {read}"
    );
}
