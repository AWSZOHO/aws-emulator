// SPDX-License-Identifier: CC0-1.0

//! What an association created FOR one managed node reports: the node it targets, and the
//! status State Manager holds for it until that node reports one of its own.
//!
//! RULE under test: a create that names its node through the deprecated `InstanceId` member
//! associates the document with THAT node — "InstanceId has been deprecated. To specify a
//! managed node ID for an association, use the Targets parameter"
//! (`CreateAssociationRequest$InstanceId`), the two spellings naming one targeting — so State
//! Manager registers the association against the criteria that name that node, and the
//! association carries a status for it from the instant it is created: the document IS
//! associated with the node, and once the run that applies it has finished the association has
//! been applied, which is the terminal status that run reached. Every `AssociationDescription`
//! of such an association — the create's own answer, a read by id, a read by the pair and the
//! answer to a status report — carries both, and a node's own report replaces the status from
//! then on. An association that selects its nodes by CRITERIA, or names no resources at all,
//! carries no such status: nothing is associated with one node for State Manager to hold a
//! status of.
//!
//! The association's own PROGRESS (`Overview`) is not that status and is asserted here to stay
//! what it was: it is what the association has been reported compliant by, so a status State
//! Manager holds for the pairing cannot move it.
//!
//! Every case goes through the front door a client uses, over the dispatch
//! [`crate::state_manager_associations`] publishes, so this suite shares one calling convention
//! and one reading of the store with the create, listing and status-report suites. Nothing here
//! sleeps for a transition: the run the create dispatched is held before its end and brought to
//! its end through the store, the one place those instants are read from.

use serde_json::{json, Value};

use crate::state_manager_associations::{
    call, created, described, finish_latest_run_of, hold_runs_before_their_end, service, AGENT,
    NODE, OTHER_NODE, SHELL,
};

/// An automation document Systems Manager publishes, whose one parameter a target map binds —
/// the targeting form that carries the no-op automation target (the same published catalogue
/// `all/state_manager_associations.rs` creates against).
const AUTOMATION: &str = "AWS-EnableS3BucketEncryption";

/// The `AssociationStatus$Name` State Manager holds for an association of a node nothing has
/// applied yet (`state::associations::ASSOCIATION_STATUS_ASSOCIATED`).
const ASSOCIATED: &str = "Associated";

/// The `AssociationStatus$Name` of one whose run has finished — the terminal status every run
/// of an association reaches here (`state::associations::ASSOCIATION_STATUS_SUCCESS`).
const APPLIED: &str = "Success";

/// One create, and what every description of the association it persists must report.
struct Row {
    case: &'static str,
    /// The members the create supplies, beside `Name`.
    request: Value,
    /// The document it associates, which is what the status names.
    document: &'static str,
    /// The `Targets` every description reports.
    targets: Value,
    /// The node the pairing names, where the create named one that way.
    paired_node: Option<&'static str>,
}

/// One row per form a create can take along the axis the rule generalises over: whether the
/// node is named the deprecated way or by criteria, whether the association is applied at all,
/// which document it associates, and the targeting forms that name no node.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a node named the deprecated way",
            request: json!({ "InstanceId": NODE }),
            document: AGENT,
            targets: json!([{ "Key": "InstanceIds", "Values": [NODE] }]),
            paired_node: Some(NODE),
        },
        Row {
            case: "another node, and a document whose parameters the create supplies",
            request: json!({
                "InstanceId": OTHER_NODE,
                "Parameters": { "commands": ["echo one"] },
            }),
            document: SHELL,
            targets: json!([{ "Key": "InstanceIds", "Values": [OTHER_NODE] }]),
            paired_node: Some(OTHER_NODE),
        },
        Row {
            case: "a node named the deprecated way, applied only at its cron interval",
            request: json!({
                "InstanceId": NODE,
                "ScheduleExpression": "cron(0 2 ? * SUN *)",
                "ApplyOnlyAtCronInterval": true,
            }),
            document: AGENT,
            targets: json!([{ "Key": "InstanceIds", "Values": [NODE] }]),
            paired_node: Some(NODE),
        },
        Row {
            case: "the same node named by criteria instead",
            request: json!({ "Targets": [{ "Key": "InstanceIds", "Values": [NODE] }] }),
            document: AGENT,
            targets: json!([{ "Key": "InstanceIds", "Values": [NODE] }]),
            paired_node: None,
        },
        Row {
            case: "a tag criterion, which names no node at all",
            request: json!({ "Targets": [{ "Key": "tag:Env", "Values": ["prod"] }] }),
            document: AGENT,
            targets: json!([{ "Key": "tag:Env", "Values": ["prod"] }]),
            paired_node: None,
        },
        Row {
            case: "a target map, so the resources are named without criteria",
            request: json!({
                "Parameters": { "BucketName": ["logs-bucket"] },
                "TargetMaps": [{ "BucketName": ["logs-bucket"] }],
            }),
            document: AUTOMATION,
            targets: json!([{
                "Key": "aws:NoOpAutomationTag",
                "Values": ["AWS-NoOpAutomationTarget-Value"],
            }]),
            paired_node: None,
        },
        Row {
            case: "no resources at all",
            request: json!({}),
            document: AGENT,
            targets: Value::Null,
            paired_node: None,
        },
    ]
}

/// The request a row makes.
fn request(row: &Row) -> Value {
    let mut request = json!({ "Name": row.document });
    for (member, value) in row
        .request
        .as_object()
        .expect("a row's members are an object")
    {
        request[member] = value.clone();
    }
    request
}

/// Assert that `description` reports the targets the row registered.
fn assert_targets(case: &str, which: &str, description: &Value, wanted: &Value) {
    assert_eq!(
        &description["Targets"], wanted,
        "case {case:?}: expected {which} to report the targets {wanted}, got {description}"
    );
}

/// Assert that `description` reports the status State Manager holds for an association of a
/// node: `name`, described by the document it associates. A row that pairs no node must report
/// no status at all.
fn assert_status(case: &str, which: &str, description: &Value, row: &Row, name: Option<&str>) {
    let Some(name) = name.filter(|_| row.paired_node.is_some()) else {
        assert!(
            description["Status"].is_null(),
            "case {case:?}: expected {which} to report no status, got {description}"
        );
        return;
    };
    assert_eq!(
        description["Status"]["Name"].as_str(),
        Some(name),
        "case {case:?}: expected {which} to report the status {name:?}, got {description}"
    );
    assert_eq!(
        description["Status"]["Message"].as_str(),
        Some(format!("Associated with {}", row.document).as_str()),
        "case {case:?}: expected {which} to name the document the status is about, got \
         {description}"
    );
    assert!(
        description["Status"]["Date"].is_number(),
        "case {case:?}: expected {which} to date the status, got {description}"
    );
    assert!(
        description["Status"]["AdditionalInfo"].is_null(),
        "case {case:?}: nothing reported a user-defined string, got {description}"
    );
}

/// The association's own progress, which the status above must leave alone: nothing has
/// reported for this association, and the status State Manager holds for the pairing is no
/// report — so its progress is that of an association no execution has reported a result for,
/// whichever status the description carries.
fn assert_progress_is_untouched(case: &str, which: &str, description: &Value) {
    assert_eq!(
        description["Overview"]["Status"].as_str(),
        Some("Pending"),
        "case {case:?}: expected {which} to report the progress of an association nothing has \
         reported for — the status held for the pairing is no report — got {description}"
    );
}

/// RULE: the node a create named the deprecated way is what the association targets and what it
/// holds a status for, through every read of it, and the status settles on the result of the run
/// that applied the association.
#[tokio::test]
async fn an_association_of_a_node_reports_that_node_and_its_status() {
    for row in rows() {
        let (router, engine) = service();
        // The run the create dispatched is held BEFORE its end, so what the reads below are
        // about is an association whose application is still being worked through.
        let created = created(&router, row.case, &request(&row)).await;
        hold_runs_before_their_end(&engine);
        let association_id = created["AssociationId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: a create mints an id, got {created}", row.case))
            .to_string();

        assert_targets(row.case, "the create", &created, &row.targets);
        assert_status(row.case, "the create", &created, &row, Some(ASSOCIATED));

        let by_id = described(&router, row.case, &json!({ "AssociationId": association_id })).await;
        assert_targets(row.case, "the read by id", &by_id, &row.targets);
        assert_status(row.case, "the read by id", &by_id, &row, Some(ASSOCIATED));
        assert_progress_is_untouched(row.case, "the read by id", &by_id);

        if let Some(node) = row.paired_node {
            let by_pair =
                described(&router, row.case, &json!({ "Name": row.document, "InstanceId": node }))
                    .await;
            assert_targets(row.case, "the read by the pair", &by_pair, &row.targets);
            assert_status(row.case, "the read by the pair", &by_pair, &row, Some(ASSOCIATED));
        }

        // Once the run that applies the association has finished, the association has been
        // applied: the status is what that run reached. A row applied only at its cron interval
        // has no run to finish, so it stays associated and nothing else.
        let applied_at_its_interval = row.request["ApplyOnlyAtCronInterval"] == json!(true);
        if !applied_at_its_interval {
            finish_latest_run_of(&engine, &association_id);
        }
        let settled =
            described(&router, row.case, &json!({ "AssociationId": association_id })).await;
        let wanted = if applied_at_its_interval {
            ASSOCIATED
        } else {
            APPLIED
        };
        assert_targets(row.case, "the settled read", &settled, &row.targets);
        assert_status(row.case, "the settled read", &settled, &row, Some(wanted));
    }
}

/// RULE: a status the NODE reports replaces the one State Manager held, and the answer to the
/// report is a faithful `AssociationDescription` — the targets included.
#[tokio::test]
async fn a_node_report_replaces_the_status_and_still_reports_the_targets() {
    for row in rows() {
        let Some(node) = row.paired_node else {
            continue;
        };
        let (router, _engine) = service();
        let created = created(&router, row.case, &request(&row)).await;
        let association_id = created["AssociationId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: a create mints an id, got {created}", row.case))
            .to_string();

        let reported = json!({
            "Name": "Failed",
            "Message": "aws:runShellScript failed with exit code 1",
            "Date": 1_700_000_000,
        });
        let (status, response) = call(
            &router,
            "UpdateAssociationStatus",
            &json!({
                "Name": row.document,
                "InstanceId": node,
                "AssociationStatus": reported,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 from UpdateAssociationStatus, got {status} with \
             {response}",
            row.case
        );
        let answered = response["AssociationDescription"].clone();
        assert_targets(row.case, "the answer to the report", &answered, &row.targets);
        assert_eq!(
            answered["Status"], reported,
            "case {:?}: expected the node's own report, got {answered}",
            row.case
        );

        // And it is what a later read reports, in place of the status State Manager held.
        let read = described(&router, row.case, &json!({ "AssociationId": association_id })).await;
        assert_eq!(
            read["Status"], reported,
            "case {:?}: expected the node's own report to be what the read serves, got {read}",
            row.case
        );
        assert_targets(row.case, "the later read", &read, &row.targets);
    }
}
