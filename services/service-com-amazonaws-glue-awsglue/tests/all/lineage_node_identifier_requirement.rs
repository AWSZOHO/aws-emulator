// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the requirement the LINEAGE node read states for the identifier it
//! addresses a node by.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rule under test: a request that supplies NO value for `Identifier` — the member left
//! out, or supplied as a string the member's modelled `@length` minimum rules out as empty — is
//! refused in the operation's own modelled `InvalidInputException` (HTTP 400) whose `Message`
//! states the requirement, and never in the cross-service `ValidationException`, which this
//! operation does not model (`smithy_query(query="operation",operation="GetLineageNode")`
//! declares AccessDeniedException, EntityNotFoundException, InternalServiceException,
//! InvalidInputException and ThrottlingException). A request that DOES carry an identifier is
//! past that refusal, whatever it is then answered with.

use serde_json::json;

use crate::wire::{call, emulator, error_code, error_message};

/// The sentence this surface states the requirement with: the parameter as its API spells one,
/// then the requirement.
const IDENTIFIER_REQUIRED: &str = "identifier is required";

/// The published bounds of `Identifier`: `LineageNodeIdentifier`, length 1..2150
/// (`smithy_query(query="operation",operation="GetLineageNode")`).
const MIN_IDENTIFIER_LENGTH: usize = 1;
const MAX_IDENTIFIER_LENGTH: usize = 2150;

/// A read that carries no identifier is the operation's own refusal, stating the requirement.
///
/// The rows differ along the two ways a request carries no value for the member — the member
/// absent and the member supplied empty — which the service reads as the same omission.
#[tokio::test]
async fn a_read_without_an_identifier_states_the_requirement() {
    let router = emulator();

    for (case, request) in [
        ("no Identifier member", json!({})),
        ("an empty Identifier", json!({ "Identifier": "" })),
    ] {
        let (status, body) = call(&router, "GetLineageNode", &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {} in {body}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            IDENTIFIER_REQUIRED,
            "case {case:?}: expected the lineage read's own sentence, got {body}"
        );
    }
}

/// An identifier the member admits is past that refusal: whatever the read then answers, it is
/// not the requirement sentence.
///
/// The rows differ along the length and the form of the identifier: each published bound of the
/// member, and the ARN form the operation documents ("both a lineage node identifier and the
/// SourceIdentifier of the lineage node are supported").
#[tokio::test]
async fn an_identifier_the_member_admits_is_past_the_requirement() {
    let router = emulator();

    let at_minimum = "n".repeat(MIN_IDENTIFIER_LENGTH);
    let at_maximum = "n".repeat(MAX_IDENTIFIER_LENGTH);
    for (case, identifier) in [
        ("the shortest identifier the member admits", at_minimum),
        ("the longest identifier the member admits", at_maximum),
        (
            "a table ARN, the source identifier form",
            "arn:aws:glue:us-east-1:000000000000:table/sales/orders".to_string(),
        ),
        (
            "a node id",
            "1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d".to_string(),
        ),
    ] {
        let (_, body) = call(&router, "GetLineageNode", &json!({ "Identifier": identifier })).await;
        assert_ne!(
            error_message(&body),
            IDENTIFIER_REQUIRED,
            "case {case:?}: an identifier the member admits is not a missing one, got {body}"
        );
    }
}

/// An identifier PAST the length its member declares keeps the boundary's constraint envelope:
/// the requirement sentence answers a member the request gave no value for, not every value the
/// member will not take.
#[tokio::test]
async fn an_identifier_past_its_modelled_length_keeps_the_constraint_envelope() {
    let router = emulator();

    for (case, length) in [
        ("one character past the maximum", MAX_IDENTIFIER_LENGTH + 1),
        ("far past the maximum", MAX_IDENTIFIER_LENGTH + 1_024),
    ] {
        let identifier = "n".repeat(length);
        let (status, body) = call(&router, "GetLineageNode", &json!({ "Identifier": identifier }))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with a body of {} bytes",
            body.to_string().len()
        );
        assert_ne!(
            error_message(&body),
            IDENTIFIER_REQUIRED,
            "case {case:?}: a value past the member's length is not a missing value, got {}",
            error_code(&body)
        );
    }
}
