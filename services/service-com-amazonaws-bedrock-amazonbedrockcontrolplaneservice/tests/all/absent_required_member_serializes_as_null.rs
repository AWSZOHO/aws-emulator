// SPDX-License-Identifier: CC0-1.0

//! The value slot of a clause about a member the request did NOT carry.
//!
//! # The rule
//!
//! The constraint envelope's clause has one slot for the serialized value the member held
//! (`<N> validation error(s) detected: Value <serialized value> at '<member path>' failed to
//! satisfy constraint: <requirement>`), and a member the request omitted serializes as the
//! literal `null`: every clause about a missing `@required` member reads
//! `Value null at '<member path>' failed to satisfy constraint: Member must not be null`.
//! The slot is never collapsed, whatever the operation, the member's shape, its binding and
//! its nesting — those decide what is done with a value the request DID carry, and an
//! absence has a serialization rather than a value to quote.
//!
//! # What the table generalises over
//!
//! The rows differ along what the rule does not turn on: the OPERATION (five of them,
//! including one whose other clauses this service is recorded quoting the value of and one it
//! is recorded stating by position alone) and the MEMBER's shape and binding (a name, a
//! structure, a pattern-constrained identifier of a shape this service states by position
//! alone, a list, a `@sensitive` name whose submitted value would be withheld, a body member
//! of a request addressed through two URI labels).
//! `tests/all/guardrail_request_refusal_sentences.rs` carries the nesting half of the same
//! rule — an absent member of a structure inside a list — over other operations again.
//!
//! One absence per row, because the request can carry no further fault: a `@required` member
//! the body omits is reported while the request is being READ, so the walk that collects the
//! other violations never runs and the envelope states exactly one clause.

use serde_json::{json, Value};

use crate::support::{emulator, Reply};

/// The requirement a clause about an absent `@required` member states
/// (`aws_smithy_schema_server::constraints` reports the member as missing; the words are
/// AWS's).
const MUST_NOT_BE_NULL: &str = "Member must not be null";

/// The envelope one violation is stated in.
const ONE_VIOLATION: &str = "1 validation error detected: ";

/// A SYSTEM_DEFINED inference profile a `modelSource.copyFrom` names, as the model spells
/// `InferenceProfileArn`
/// (`smithy_query(query="operation",operation="CreateInferenceProfile")`).
fn system_profile_arn() -> String {
    format!(
        "arn:aws:bedrock:{}:{}:inference-profile/us.amazon.nova-lite-v1:0",
        crate::support::REGION,
        crate::support::ACCOUNT
    )
}

/// The `message` a refused answer carries, asserting it IS the modelled refusal first.
fn refusal_message(case: &str, reply: &Reply) -> String {
    assert_eq!(
        (reply.status, reply.error.as_deref()),
        (400, Some("ValidationException")),
        "case {case:?}: expected 400 ValidationException, got {} {:?}",
        reply.status,
        reply.body
    );
    reply
        .get("message")
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the refusal carries no message: {:?}",
                reply.body
            )
        })
        .to_string()
}

/// One row: a request with one `@required` member taken out of it, and the member path the
/// clause names.
struct Row {
    case: &'static str,
    method: &'static str,
    path: &'static str,
    body: Value,
    member: &'static str,
}

#[tokio::test]
async fn an_absent_required_member_fills_the_value_slot_with_null() {
    let emulator = emulator();
    let rows = vec![
        // The two `@required` members of one create, each absent on its own: a structure and
        // a pattern-constrained name.
        Row {
            case: "CreateInferenceProfile carrying no modelSource",
            method: "POST",
            path: "/inference-profiles",
            body: json!({ "inferenceProfileName": "profile without a source", "tags": [] }),
            member: "modelSource",
        },
        Row {
            case: "CreateInferenceProfile carrying no inferenceProfileName",
            method: "POST",
            path: "/inference-profiles",
            body: json!({ "modelSource": { "copyFrom": system_profile_arn() }, "tags": [] }),
            member: "inferenceProfileName",
        },
        // `name` is `@sensitive`: a value the request CARRIES there is withheld from the
        // clause, while an absence is still serialized.
        Row {
            case: "CreateAutomatedReasoningPolicy carrying no name",
            method: "POST",
            path: "/automated-reasoning-policies",
            body: json!({ "description": "a policy with no name" }),
            member: "name",
        },
        // `modelSourceIdentifier` is of a shape this service states by position alone when a
        // value IS submitted for it; the request below carries one and omits the structure
        // beside it.
        Row {
            case: "CreateMarketplaceModelEndpoint carrying no endpointConfig",
            method: "POST",
            path: "/marketplace-model/endpoints",
            body: json!({
                "modelSourceIdentifier":
                    "arn:aws:sagemaker:us-west-2:000000000000:hub-content/SageMakerPublicHub/\
                     Model/example-model/1.0.0",
                "endpointName": "marketplace-endpoint",
            }),
            member: "endpointConfig",
        },
        // An operation whose other clauses this service is recorded QUOTING the value of, over
        // a LIST member: `BatchDeleteEvaluationJob$jobIdentifiers`.
        Row {
            case: "BatchDeleteEvaluationJob carrying no jobIdentifiers",
            method: "POST",
            path: "/evaluation-jobs/batch-delete",
            body: json!({}),
            member: "jobIdentifiers",
        },
        // An operation whose other clauses this service is recorded stating by POSITION
        // ALONE, over a body member of a request addressed through two URI labels
        // (`modelProvider` is `anthropic`, one of the values the model declares for
        // `DataRetentionStorageModelProvider`).
        Row {
            case: "PutProjectDataRetentionStorage carrying no storageDestination",
            method: "PUT",
            path: "/v1/projects/retention-project/data_retention/storage/anthropic",
            body: json!({}),
            member: "storageDestination",
        },
    ];

    for row in rows {
        let case = row.case;
        let reply = emulator
            .call(row.method, row.path, Some(row.body))
            .await;
        let stated = refusal_message(case, &reply);
        let member = row.member;
        let expected = format!(
            "{ONE_VIOLATION}Value null at '{member}' failed to satisfy constraint: \
             {MUST_NOT_BE_NULL}"
        );
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}
