// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of the `Message` a request refused at the boundary carries —
//! the constraint classes the service's own validation layer declines, which the framework
//! walk refuses before any handler runs.
//!
//! RULE: the refusal is reported in the counted constraint envelope
//! (`N validation error(s) detected: Value '<value>' at '<member path>' failed to satisfy
//! constraint: <requirement>`) and the two renderings inside a clause are AWS's: a
//! `@pattern` requirement quotes the expression WITHOUT the whole-value `^`…`$` pair the
//! model wraps it in, and an enumerated type's admissible values are listed in the order the
//! front door's own table of them is walked rather than in the model's declaration order.
//!
//! Which refusals are reported in that envelope at all is a fact about the PLANE serving the
//! call: the export-job plane reports every constraint class there, where the rest of this
//! service states a sentence of its own for a value outside a `@range`
//! (`tests/all/parameter_range_refusals.rs` holds that half).
//!
//! Every case drives the real restJson1 wire path through `MultiServiceRouter` — an
//! `@httpLabel`-bound id, an `@httpQuery` enum and a body member nested inside a union — so
//! a clause reworded anywhere on that path fails here.

use serde_json::{json, Value};

// The emulator-with-the-service harness every suite of this crate drives, reused rather
// than rebuilt here, so no second copy of the request signing can drift from it.
use crate::security_hub_core_loop::Harness;

/// An emulator whose caller has the V2 subscription the export-job plane stands behind, so a
/// refusal there is about the request's values and not about the caller.
async fn subscribed() -> Harness {
    let harness = Harness::new();
    let (status, body) = harness.call("POST", "/hubv2", Some(json!({}))).await;
    assert_eq!(
        status, 200,
        "EnableSecurityHubV2 must succeed, got {status} with {body}"
    );
    harness
}

/// The refusal's message.
///
/// Two envelopes carry one: this service's own spells the member `Message`, and the
/// framework's counted constraint envelope — the one every refusal of the export-job plane is
/// rendered in — spells it `message`.
fn message(body: &Value) -> String {
    for key in ["Message", "message"] {
        if let Some(stated) = body[key].as_str() {
            return stated.to_string();
        }
    }
    panic!("a refusal carries a message: {body}")
}

/// The clause a refusal of ONE value states, in the counted envelope the framework renders.
fn one_error(value: &str, path: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{path}' failed to satisfy constraint: \
         {requirement}"
    )
}

/// One row: the request that carries a value outside a modelled constraint, and the clause
/// the refusal has to state about it.
struct Case {
    /// What the row is about, named in every assertion.
    case: &'static str,
    /// The request's method, path and body, exactly as the wire carries them.
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// The value the request carried, which the clause quotes back.
    value: &'static str,
    /// The member path the clause names.
    member: &'static str,
    /// The requirement the clause states after the constraint marker.
    requirement: String,
}

/// RULE: the EXPORT-JOB plane reports every constraint class in that counted envelope,
/// where the rest of this service states a sentence of its own for a value outside a
/// `@range` — so which words a refusal carries is a fact about the plane serving it and not
/// about the class the request broke.
///
/// The rows span the classes a request of that plane can break (a value past a published
/// ceiling, one below a published floor, a value under a published length floor) and close
/// with the contrasting plane, which states the same class in its own sentence.
#[tokio::test]
async fn the_export_job_plane_reports_every_class_in_the_counted_envelope() {
    let harness = subscribed().await;

    // (case, method, path, body, the whole message the refusal carries)
    let rows: Vec<(&str, &str, &str, Option<Value>, String)> = vec![
        (
            // `ExportMaxResults` is 1..20 (`smithy_query(query="operation",
            // operation="ListExportJobsV2")`).
            "a page size past the export-job plane's ceiling",
            "GET",
            "/exportjobsv2?MaxResults=21",
            None,
            one_error(
                "21",
                "maxResults",
                "Member must have value less than or equal to 20",
            ),
        ),
        (
            "a page size below the export-job plane's floor",
            "GET",
            "/exportjobsv2?MaxResults=0",
            None,
            one_error(
                "0",
                "maxResults",
                "Member must have value greater than or equal to 1",
            ),
        ),
        (
            // `ExportName` is 1..256 (`smithy_query(query="shape", shape="ExportName")`).
            "an export job name under the published length floor",
            "POST",
            "/exportjobsv2",
            Some(json!({
                "Name": "",
                "Destination": {
                    "S3": {
                        "BucketArn": "arn:aws:s3:::findings-export",
                        "KmsKeyArn": "arn:aws:kms:us-east-1:000000000000:key/export",
                    },
                },
                "OutputConfiguration": { "Findings": { "Format": "CSV" } },
            })),
            one_error(
                "",
                "name",
                "Member must have length greater than or equal to 1",
            ),
        ),
        (
            // The contrasting plane: `ListAutomationRulesV2`'s own `MaxResults` is 1..100,
            // and its refusal is this service's parameter sentence.
            "a page size past another plane's ceiling",
            "GET",
            "/automationrulesv2/list?MaxResults=101",
            None,
            "Invalid parameter 'MaxResults'. '101' is greater than maximum value: 100."
                .to_string(),
        ),
    ];

    for (case, method, path, body, expected) in rows {
        let (status, response) = harness.call(method, path, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {response}"
        );
        let actual = message(&response);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected message {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: a `@pattern` requirement names the expression the member's value had to match with
/// the whole-value `^`…`$` pair the model wraps it in DROPPED, and an expression carrying no
/// such pair is named exactly as the model writes it.
///
/// The rows span the ways a patterned value reaches the service and the forms its expression
/// takes: an `@httpLabel` id on two different operations, a body member whose expression
/// bounds a repetition, and a member whose expression is anchored at neither end.
#[tokio::test]
async fn a_pattern_refusal_names_the_expression_without_its_whole_value_anchors() {
    let harness = subscribed().await;

    // A body `StartExportJobV2` is refused for its `ClientToken` alone: every other member
    // it carries satisfies the model.
    let start_job = |token: &str| {
        json!({
            "Destination": {
                "S3": {
                    "BucketArn": "arn:aws:s3:::findings-export",
                    "KmsKeyArn": "arn:aws:kms:us-east-1:000000000000:key/export",
                },
            },
            "OutputConfiguration": { "Findings": { "Format": "CSV" } },
            "ClientToken": token,
        })
    };

    /// One row, over the expression the clause has to name.
    fn pattern_case(
        case: &'static str,
        method: &'static str,
        path: &str,
        body: Option<Value>,
        value: &'static str,
        member: &'static str,
        expression: &str,
    ) -> Case {
        Case {
            case,
            method,
            path: path.to_string(),
            body,
            value,
            member,
            requirement: format!(
                "Member must satisfy regular expression pattern: {expression}"
            ),
        }
    }

    let rows: Vec<Case> = vec![
        // `ExportJobId` is `^[a-z0-9]+$` (`smithy_query(query="shape",
        // shape="ExportJobId")`).
        pattern_case(
            "a hyphenated export job id, cancelled",
            "POST",
            "/exportjobsv2/export-job-1/cancel",
            None,
            "export-job-1",
            "exportJobId",
            "[a-z0-9]+",
        ),
        pattern_case(
            "an upper-cased export job id, read",
            "GET",
            "/exportjobsv2/EXPORTJOBUPPER",
            None,
            "EXPORTJOBUPPER",
            "exportJobId",
            "[a-z0-9]+",
        ),
        pattern_case(
            "an export job id carrying punctuation, read",
            "GET",
            "/exportjobsv2/job.1",
            None,
            "job.1",
            "exportJobId",
            "[a-z0-9]+",
        ),
        // `ClientToken` is `^[\x21-\x7E]{1,64}$` (`smithy_query(query="shape",
        // shape="ClientToken")`): a space is outside the printable run.
        pattern_case(
            "a client token holding a space",
            "POST",
            "/exportjobsv2",
            Some(start_job("start job")),
            "start job",
            "clientToken",
            r"[\x21-\x7E]{1,64}",
        ),
        // `NonEmptyString` is `\S`, which anchors neither end
        // (`smithy_query(query="shape", shape="NonEmptyString")`), so nothing is dropped
        // from it.
        pattern_case(
            "an all-whitespace automation rule identifier",
            "GET",
            "/automationrulesv2/%20",
            None,
            " ",
            "identifier",
            r"\S",
        ),
    ];

    assert_cases(&harness, rows).await;
}

/// Drive each row over the wire and hold its refusal to the clause the row states.
async fn assert_cases(harness: &Harness, rows: Vec<Case>) {
    for row in rows {
        let case = row.case;
        let (status, response) = harness.call(row.method, &row.path, row.body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {response}"
        );
        let expected = one_error(row.value, row.member, &row.requirement);
        let actual = message(&response);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected message {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: a value outside an enumerated type names that type's admissible set in the order
/// the front door's own table of those values is walked — ascending bucket of each value's
/// own string hash — not in the order the model declares them.
///
/// The rows span where an enumerated value travels (an `@httpQuery` member and a body member
/// nested inside a union) and two different enumerated types, so the order is shown to be the
/// TYPE's rather than one member's.
#[tokio::test]
async fn an_enum_refusal_lists_the_value_set_in_the_front_doors_order() {
    let harness = subscribed().await;

    /// One row, over the set the clause has to list.
    fn enum_case(
        case: &'static str,
        method: &'static str,
        path: &str,
        body: Option<Value>,
        value: &'static str,
        member: &'static str,
        listed: &str,
    ) -> Case {
        Case {
            case,
            method,
            path: path.to_string(),
            body,
            value,
            member,
            requirement: format!("Member must satisfy enum value set: {listed}"),
        }
    }

    let rows: Vec<Case> = vec![
        // `ExportStatus` (`smithy_query(query="shape", shape="ExportStatus")`).
        enum_case(
            "an export status the type does not declare, filtered on",
            "GET",
            "/exportjobsv2?Status=PENDING",
            None,
            "PENDING",
            "status",
            "[SUCCEEDED, CANCELLED, FAILED, RUNNING]",
        ),
        // `FindingsExportFormat` (`smithy_query(query="shape",
        // shape="FindingsExportFormat")`), reached inside the `ExportOutput` union.
        enum_case(
            "an export format the type does not declare, requested",
            "POST",
            "/exportjobsv2",
            Some(json!({
                "Destination": {
                    "S3": {
                        "BucketArn": "arn:aws:s3:::findings-export",
                        "KmsKeyArn": "arn:aws:kms:us-east-1:000000000000:key/export",
                    },
                },
                "OutputConfiguration": { "Findings": { "Format": "PARQUET" } },
            })),
            "PARQUET",
            "outputConfiguration.findings.format",
            "[OCSF_JSON, CSV]",
        ),
    ];

    assert_cases(&harness, rows).await;
}
