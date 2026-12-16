// SPDX-License-Identifier: CC0-1.0

//! The two refusals an integration table property call's `ResourceArn` earns, and which value
//! earns which.
//!
//! RULE: every call that addresses an override record by `ResourceArn`
//! (`CreateIntegrationTableProperties`, `GetIntegrationTableProperties`,
//! `UpdateIntegrationTableProperties`, `DeleteIntegrationTableProperties`) reads that member in
//! two steps and reports them with two different sentences, both as the modelled
//! `ValidationException` with HTTP 400: a value that is not written as an ARN at all — the six
//! colon-separated fields `arn:<partition>:<service>:<region>:<account>:<resource>` — carries no
//! resource to name, so it is refused on its FORM, as a resource ARN that is not formatted
//! correctly; a value that IS an ARN but names a resource no such record can belong to —
//! another service's namespace, or a Glue resource type these calls do not take — is refused as
//! an invalid resource arn. The four calls read the member through one reader, so each of them
//! answers one value with one sentence.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what the rule generalises over: how a value misses the ARN form (no
//! colon at all, a resource path, the bare `arn` prefix, one field short of the form, an ARN
//! carried inside another value, a value at the member's own length ceiling) and how an ARN
//! misses the resource (another service, a Glue type these records never belong to, a resource
//! portion carrying no name, an empty resource portion), with the five- and six-field values
//! sitting on either side of the one boundary the rule turns on.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ACCOUNT_ID, REGION};

/// The longest value `ResourceArn` admits: "String512, len 1..512"
/// (`smithy_query operation=UpdateIntegrationTableProperties`).
const MAX_RESOURCE_ARN_LENGTH: usize = 512;

/// Which of the two steps a value fails at, which is what decides the sentence it earns.
#[derive(Debug, Clone, Copy)]
enum Refused {
    /// The value is not written as an ARN at all.
    OnItsForm,
    /// The value is an ARN naming a resource these records never belong to.
    OnItsResource,
}

/// The sentence a value refused at `step` earns, around its one variable part — the value the
/// request sent, taken verbatim.
fn expected_message(step: Refused, resource_arn: &str) -> String {
    match step {
        Refused::OnItsForm => format!("Resource ARN {resource_arn} is not formatted correctly."),
        Refused::OnItsResource => format!("Encountered invalid resource arn {resource_arn}"),
    }
}

/// One row: the case, the `ResourceArn` it sends and the step that value fails at.
struct Row {
    case: &'static str,
    resource_arn: String,
    step: Refused,
}

/// A value at the member's length ceiling that is no ARN: the ceiling is a length and not a
/// form, so a value may be as long as the member admits and still carry no ARN.
fn longest_non_arn() -> String {
    "x".repeat(MAX_RESOURCE_ARN_LENGTH)
}

/// The rows: every way a value misses the form, then every way an ARN misses the resource.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a value carrying no colon at all",
            resource_arn: "not-an-arn".to_string(),
            step: Refused::OnItsForm,
        },
        Row {
            case: "a bare resource name",
            resource_arn: "my-connection".to_string(),
            step: Refused::OnItsForm,
        },
        Row {
            case: "a resource path with no ARN around it",
            resource_arn: "connection/orders".to_string(),
            step: Refused::OnItsForm,
        },
        Row {
            case: "the bare ARN prefix",
            resource_arn: "arn".to_string(),
            step: Refused::OnItsForm,
        },
        Row {
            case: "an ARN missing everything after its service",
            resource_arn: "arn:aws:glue".to_string(),
            step: Refused::OnItsForm,
        },
        Row {
            case: "one field short of the ARN form",
            resource_arn: format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}"),
            step: Refused::OnItsForm,
        },
        Row {
            case: "an ARN carried inside another value",
            resource_arn: format!("AWS:arn:aws:glue:{REGION}:{ACCOUNT_ID}:database/sales"),
            step: Refused::OnItsForm,
        },
        Row {
            case: "a value at the member's own length ceiling that is no ARN",
            resource_arn: longest_non_arn(),
            step: Refused::OnItsForm,
        },
        Row {
            case: "the ARN form with an empty resource portion",
            resource_arn: format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:"),
            step: Refused::OnItsResource,
        },
        Row {
            case: "another service's namespace",
            resource_arn: "arn:aws:s3:::bucket/key".to_string(),
            step: Refused::OnItsResource,
        },
        Row {
            // The zero-ETL target of a recorded integration lives in another service.
            case: "a Redshift Serverless namespace ARN",
            resource_arn: format!(
                "arn:aws:redshift-serverless:{REGION}:{ACCOUNT_ID}:namespace/warehouse"
            ),
            step: Refused::OnItsResource,
        },
        Row {
            case: "a Glue resource type these records never belong to",
            resource_arn: format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:crawler/nightly"),
            step: Refused::OnItsResource,
        },
        Row {
            case: "a Glue database ARN carrying no name",
            resource_arn: format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:database/"),
            step: Refused::OnItsResource,
        },
    ]
}

/// The request each operation addresses one row's `ResourceArn` with: the two members every
/// one of them takes, plus the target configuration the two writes carry — stated so that every
/// rule decided on the request body alone is satisfied and the `ResourceArn` is what the call
/// is refused for.
fn request_for(operation: &str, resource_arn: &str) -> Value {
    let mut body = json!({ "ResourceArn": resource_arn, "TableName": "orders" });
    if matches!(
        operation,
        "CreateIntegrationTableProperties" | "UpdateIntegrationTableProperties"
    ) {
        body["TargetTableConfig"] = json!({ "TargetTableName": "orders_replica" });
    }
    body
}

/// Every call that addresses a record by `ResourceArn`, so one value is asserted against the
/// whole family rather than against the one operation a recording happened to exercise.
const OPERATIONS: [&str; 4] = [
    "CreateIntegrationTableProperties",
    "GetIntegrationTableProperties",
    "UpdateIntegrationTableProperties",
    "DeleteIntegrationTableProperties",
];

/// Each row's value is refused by every one of the four calls with the sentence its own step
/// states, under the modelled `ValidationException`.
#[tokio::test]
async fn a_resource_arn_is_refused_on_its_form_before_it_is_refused_on_its_resource() {
    let router: MultiServiceRouter = emulator();
    for row in &rows() {
        let expected = expected_message(row.step, &row.resource_arn);
        for operation in OPERATIONS {
            let (status, body) = call(
                &router,
                operation,
                &request_for(operation, &row.resource_arn),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?} through {operation}: expected 400, got {status} with {body}",
                case = row.case,
            );
            let code = error_code(&body);
            assert!(
                code.ends_with("ValidationException"),
                "case {case:?} through {operation}: expected ValidationException, got {code:?} \
                 with {body}",
                case = row.case,
            );
            let message = error_message(&body);
            assert_eq!(
                message, expected,
                "case {case:?} through {operation}: expected {expected:?}, got {message:?}",
                case = row.case,
            );
        }
    }
}

/// The form is the only thing the first step reads: a well-formed ARN of a leg this account
/// holds no record for gets PAST both steps and is answered with the family's miss instead, so
/// neither refusal above is reached for a value that addresses a resource.
#[tokio::test]
async fn an_arn_that_addresses_a_leg_is_not_refused_on_its_form_or_its_resource() {
    let router = emulator();
    let resource_arn = format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:connection/zero-etl");
    for operation in OPERATIONS {
        let (status, body) = call(&router, operation, &request_for(operation, &resource_arn)).await;
        let message = error_message(&body);
        assert_eq!(
            status, 400,
            "case a leg with no record through {operation}: expected 400, got {status} with \
             {body}"
        );
        assert!(
            !message.contains("is not formatted correctly")
                && !message.contains("invalid resource arn"),
            "case a leg with no record through {operation}: expected the miss of the record \
             rather than a refusal of the ARN, got {message:?}"
        );
    }
}
