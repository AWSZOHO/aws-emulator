// SPDX-License-Identifier: CC0-1.0

//! How Security Hub refuses a request that leaves out a member its operation's input
//! declares `@required`.
//!
//! RULE: such a request is answered HTTP 400 with the client-input error the addressed
//! operation's own model declares, in the envelope every failure of this service carries —
//! the exception's name in `Code`, in `Type` and in the `x-amzn-errortype` header, the
//! response's own `RequestId`, and a `Message` naming the parameter the request left out and
//! nothing else, because the request carried no value for it to state.
//!
//! Which WORDS the omission is stated in is a fact about the surface serving the call, not
//! about the member: the CSPM surface, whose model declares `InvalidInputException`, names
//! the parameter in a sentence of its own, where the Smithy-validated surface, whose model
//! declares `ValidationException`, records the same omission as one clause of the
//! framework's counted constraint envelope. The split is per CLASS and not per operation:
//! an operation of that second surface still states this service's own sentence for a value
//! outside a `@range`.
//!
//! Every case drives the real restJson1 wire path through `MultiServiceRouter`, so a status,
//! a header or a serialized member that is wrong on the wire fails here.

use serde_json::{json, Value};

// The harness, the answer and the envelope assertion the sibling boundary-refusal suite
// already drives the wire with, reused rather than copied, so the two suites cannot drift
// into two different request signings.
use crate::parameter_range_refusals::{assert_refused, Harness};

/// The client-input error the CSPM surface declares, which every row below is refused with.
const INVALID_INPUT_EXCEPTION: &str = "InvalidInputException";

/// The client-input error the Smithy-validated surface declares.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// One request that leaves out a required member, and the parameter its refusal names.
struct Omitted {
    /// The operation addressed, named in every assertion.
    operation: &'static str,
    /// Its `@http` method and path.
    method: &'static str,
    path: &'static str,
    /// The body it carries — every member of it satisfies the model, so the refusal is
    /// about the one the request leaves out.
    body: Option<Value>,
    /// The parameter the refusal names, as this model spells it.
    parameter: &'static str,
}

impl Omitted {
    /// The sentence this request earns.
    fn message(&self) -> String {
        format!("Missing required parameter: '{}'.", self.parameter)
    }
}

/// The requests the rows below send, with the member each leaves out
/// (`smithy_query(query="operation", operation="GetConfigurationPolicyAssociation,\
/// StartConfigurationPolicyAssociation,CreateActionTarget,CreateInsight,UpdateFindings,\
/// BatchGetConfigurationPolicyAssociations,BatchEnableStandards")` reports each input's
/// `required` members).
///
/// They span what the rule generalises over: which member is omitted and which shape it
/// targets (a union, a string, a structure, a list), the HTTP method the request uses,
/// whether the omitted member is the input's only required one or one of several, and a
/// member nested inside an element of a submitted list rather than at the top level.
fn omitted() -> Vec<Omitted> {
    vec![
        Omitted {
            operation: "GetConfigurationPolicyAssociation",
            method: "POST",
            path: "/configurationPolicyAssociation/get",
            body: Some(json!({})),
            parameter: "Target",
        },
        Omitted {
            operation: "StartConfigurationPolicyAssociation",
            method: "POST",
            path: "/configurationPolicyAssociation/associate",
            // The second of its two required members is supplied, so the refusal is about
            // the first alone.
            body: Some(json!({ "Target": { "AccountId": "000000000000" } })),
            parameter: "ConfigurationPolicyIdentifier",
        },
        Omitted {
            operation: "CreateActionTarget",
            method: "POST",
            path: "/actionTargets",
            body: Some(json!({ "Name": "Send to remediation", "Description": "remediate" })),
            parameter: "Id",
        },
        Omitted {
            operation: "CreateInsight",
            method: "POST",
            path: "/insights",
            body: Some(json!({ "Name": "critical findings", "Filters": {} })),
            parameter: "GroupByAttribute",
        },
        Omitted {
            operation: "UpdateFindings",
            method: "PATCH",
            path: "/findings",
            body: Some(json!({ "RecordState": "ACTIVE" })),
            parameter: "Filters",
        },
        Omitted {
            operation: "BatchGetConfigurationPolicyAssociations",
            method: "POST",
            path: "/configurationPolicyAssociation/batchget",
            body: Some(json!({})),
            parameter: "ConfigurationPolicyAssociationIdentifiers",
        },
        Omitted {
            operation: "BatchEnableStandards",
            method: "POST",
            path: "/standards/register",
            // The batch itself is inside its published length bounds; the element it
            // carries is the thing that leaves a required member out.
            body: Some(json!({ "StandardsSubscriptionRequests": [{}] })),
            parameter: "StandardsSubscriptionRequests[0].StandardsArn",
        },
    ]
}

/// RULE: a request that leaves out a required member of a CSPM operation is refused with
/// `InvalidInputException` naming that parameter, in this service's error envelope.
///
/// The rows are every request above, each sent twice: the refusal is about the request, so
/// repeating it must repeat the classification.
#[tokio::test]
async fn an_omitted_required_member_is_refused_naming_the_parameter() {
    let harness = Harness::subscribed().await;
    for request in omitted() {
        for attempt in 1..=2 {
            let case = format!(
                "{} without {} (attempt {attempt})",
                request.operation, request.parameter
            );
            let answer = harness
                .call(request.method, request.path, request.body.clone())
                .await;
            assert_refused(
                &case,
                &answer,
                INVALID_INPUT_EXCEPTION,
                &request.message(),
            );
        }
    }
}

/// RULE: the sentence states the parameter and nothing else — no counted-envelope clause,
/// no constraint requirement and no member path in the framework's own lowerCamel spelling
/// leaks into it.
#[tokio::test]
async fn the_sentence_names_the_parameter_and_nothing_else() {
    let harness = Harness::subscribed().await;
    for request in omitted() {
        let case = format!("{} without {}", request.operation, request.parameter);
        let answer = harness
            .call(request.method, request.path, request.body.clone())
            .await;
        let message = answer.member("Message");
        assert_eq!(
            message,
            request.message(),
            "case {case:?}: expected {:?}, got {message:?}",
            request.message()
        );
        for leaked in ["validation error", "failed to satisfy constraint", "null"] {
            assert!(
                !message.contains(leaked),
                "case {case:?}: the sentence states the parameter alone, got {message:?}"
            );
        }
    }
}

/// RULE: a request that supplies every required member is not refused for one — the refusal
/// is of an OMISSION, so what each of these calls then answers is its own business.
#[tokio::test]
async fn a_request_that_supplies_every_required_member_is_not_refused_for_one() {
    let harness = Harness::subscribed().await;

    // (case, method, path, body) — each request's required members are all present.
    let supplied: Vec<(&str, &str, &str, Option<Value>)> = vec![
        (
            "GetConfigurationPolicyAssociation with a Target",
            "POST",
            "/configurationPolicyAssociation/get",
            Some(json!({ "Target": { "AccountId": "000000000000" } })),
        ),
        (
            "StartConfigurationPolicyAssociation with both",
            "POST",
            "/configurationPolicyAssociation/associate",
            Some(json!({
                "ConfigurationPolicyIdentifier": "SELF_MANAGED_SECURITY_HUB",
                "Target": { "AccountId": "000000000000" },
            })),
        ),
        (
            "CreateActionTarget with all three",
            "POST",
            "/actionTargets",
            Some(json!({
                "Name": "Send to remediation",
                "Description": "remediate",
                "Id": "Remediation",
            })),
        ),
        (
            "CreateInsight with all three",
            "POST",
            "/insights",
            Some(json!({
                "Name": "critical findings",
                "Filters": {},
                "GroupByAttribute": "SeverityLabel",
            })),
        ),
        (
            "BatchEnableStandards with a StandardsArn in every element",
            "POST",
            "/standards/register",
            Some(json!({
                "StandardsSubscriptionRequests": [{
                    "StandardsArn": "arn:aws:securityhub:us-east-1::standards/aws-foundational-security-best-practices/v/1.0.0",
                }],
            })),
        ),
    ];

    for (case, method, path, body) in supplied {
        let answer = harness.call(method, path, body).await;
        let rendered = answer.body.to_string();
        assert!(
            !rendered.contains("Missing required parameter"),
            "case {case:?}: a request that omits nothing must not be refused for an \
             omission, got {} with {rendered}",
            answer.status
        );
    }
}

/// RULE: the surface whose model declares `ValidationException` records the same omission
/// in the framework's counted constraint envelope instead — and still states this service's
/// own sentence for a value outside a `@range`, so which words a refusal carries follows the
/// CLASS the request broke and not the operation alone.
#[tokio::test]
async fn the_validation_exception_surface_records_an_omission_in_the_counted_envelope() {
    let harness = Harness::subscribed().await;

    // (case, body, the whole message the refusal carries)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "GetFindingsTrendsV2 with its window omitted",
            json!({}),
            "1 validation error detected: Value null at 'startTime' failed to satisfy \
             constraint: Member must not be null",
        ),
        (
            "GetFindingsTrendsV2 with a page size below its floor",
            json!({
                "StartTime": 1_764_547_200,
                "EndTime": 1_765_238_400,
                "MaxResults": 0,
            }),
            "Invalid parameter 'MaxResults'. '0' is less than minimum value: '1'.",
        ),
    ];

    for (case, body, expected) in rows {
        let answer = harness
            .call("POST", "/findingsTrendsv2", Some(body))
            .await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected 400, got {} with {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_type, VALIDATION_EXCEPTION,
            "case {case:?}: expected the x-amzn-errortype header {VALIDATION_EXCEPTION:?}, \
             got {:?}",
            answer.error_type
        );
        // Two envelopes carry a message: this service's own spells the member `Message`,
        // and the framework's counted constraint envelope spells it `message`.
        let actual = if answer.member("Message").is_empty() {
            answer.member("message")
        } else {
            answer.member("Message")
        };
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the message {expected:?}, got {actual:?}"
        );
        assert!(
            !actual.contains("Missing required parameter"),
            "case {case:?}: this surface does not name an omitted parameter in a sentence, \
             got {actual:?}"
        );
    }
}
