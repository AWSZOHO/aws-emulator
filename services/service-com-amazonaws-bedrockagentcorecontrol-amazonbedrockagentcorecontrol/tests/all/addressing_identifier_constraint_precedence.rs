// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal this control plane answers a request that addresses its resource by an
//! identifier the member naming it cannot admit, driven end to end over the wire path (a
//! `restJson1` request through the multi-service router into the mounted service).
//!
//! THE RULE UNDER TEST: an identifier bound to an `@httpLabel` that falls outside the
//! `@pattern` or `@length` its member declares is refused by input validation — the modelled
//! `ValidationException` at HTTP 400, naming that member and the constraint it broke — ahead of
//! the access decision, for every resource family of this endpoint except the two whose own
//! recorded refusal shows that backend taking the access decision first
//! (`src/service/authorization.rs` names them and states the evidence). A client that cannot
//! tell "your request is malformed" from "you may not do this" grants itself permissions it
//! already holds and never learns which identifier it got wrong.
//!
//! WHAT THE RULE DOES NOT COVER, asserted beside it so it stays bounded:
//!
//! * the two families that order the two stages the other way round still answer the access
//!   decision for the same caller and the same kind of identifier;
//! * a caller no readable statement allows the action to is refused 403 whatever family it
//!   calls: the ORDER only decides what the callers IAM does not refuse are told, never
//!   whether IAM refuses;
//! * an identifier INSIDE its member's format reaches the operation, which answers the modelled
//!   not-found for one naming nothing.
//!
//! The rows span what the rule generalises over: the resource family (configuration bundles,
//! datasets, payments, the policy surface, memories, gateways and harnesses), the method (GET,
//! POST, DELETE, PATCH), the position of the offending label (the only label of a route, and
//! the PARENT label of a child route), and the way the identifier leaves its member's format (a
//! leading digit the grammar admits nowhere, no minted suffix at all, upper case where the
//! grammar admits none, a character outside the member's class, and a value past the length the
//! grammar bounds).
//!
//! Every call below is signed with the credential this emulator publishes — the caller the
//! recorded sessions this rule comes from were signed as — through the harness
//! `runtime_identifier_authorization.rs` already drives this decision with, reused rather than
//! copied.
//!
//! Sources: `smithy_query(query="operation", operation="GetConfigurationBundle,\
//! GetConfigurationBundleVersion,ListConfigurationBundleVersions,GetDataset,DeleteDataset,\
//! GetPaymentManager,GetPaymentConnector,GetPolicyEngineSummary,UpdatePolicyEngine,GetMemory,\
//! GetGateway,GetHarness,GetAgentRuntime,GetCapacityProvider")` for every route, the member it
//! addresses its resource by, and that member's `@pattern` and `@length`.

use serde_json::{json, Value};

use crate::runtime_identifier_authorization::{
    allow, Harness, AMBIENT_KEY_ID, REGION, USER_KEY_ID,
};

/// The error codes `restJson1` carries in `__type` and in `x-amzn-errortype`.
const VALIDATION_EXCEPTION: &str = "ValidationException";
/// See [`VALIDATION_EXCEPTION`].
const ACCESS_DENIED: &str = "AccessDeniedException";
/// See [`VALIDATION_EXCEPTION`].
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The text that separates a constraint clause's subject from the requirement it states, which
/// every form of this endpoint's refusal carries and no access refusal does.
const CONSTRAINT_CLAUSE: &str = "failed to satisfy constraint";

/// The clause an access refusal of this endpoint opens with, which no constraint refusal
/// carries.
const NOT_AUTHORIZED_CLAUSE: &str = "is not authorized to perform";

/// A `paymentConnectorId` inside `PaymentConnectorId`'s `@length(12, 211)` and its
/// `@pattern`, so the child label of the payments route below is never the member at fault.
const VALID_CONNECTOR_ID: &str = "connector-abcdefghij";

/// A `policyEngineId` inside `ResourceId`'s `@length(12, 59)` and its `@pattern`, so the parent
/// label of the nested policy route below is never the member at fault.
const VALID_POLICY_ENGINE_ID: &str = "Engine-abcdefghij";

/// One request of the table: what it is a case of, how it is sent, and the member whose
/// constraint the refusal must state.
struct Addressed {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    member: &'static str,
}

/// Every family whose backend states the member's own clause ahead of the access decision, one
/// row per (family, method, way the identifier leaves its member's format).
fn validated_rows() -> Vec<Addressed> {
    // A datasetId past the 110 characters `DatasetId`'s grammar bounds: the length is part of
    // the expression, so no shorter member declares it separately.
    let over_long_dataset = "d".repeat(111);
    vec![
        Addressed {
            // The form a caller derives from a bundle name: a stem with no minted
            // `-<10 characters>` suffix at all.
            case: "GetConfigurationBundle, a bundleId carrying no minted suffix",
            method: "GET",
            uri: "/configuration-bundles/probenosuffix".to_string(),
            body: None,
            member: "bundleId",
        },
        Addressed {
            case: "GetConfigurationBundleVersion, the parent bundleId with a leading digit",
            method: "GET",
            uri: "/configuration-bundles/9bundle-abcdefghij/versions/\
                  00000000-0000-0000-0000-000000000000"
                .to_string(),
            body: None,
            member: "bundleId",
        },
        Addressed {
            case: "ListConfigurationBundleVersions, the same parent label on a POST route",
            method: "POST",
            uri: "/configuration-bundles/9bundle-abcdefghij/versions".to_string(),
            body: None,
            member: "bundleId",
        },
        Addressed {
            case: "GetDataset, a datasetId carrying a character its class excludes",
            method: "GET",
            uri: "/datasets/bad.dataset".to_string(),
            body: None,
            member: "datasetId",
        },
        Addressed {
            case: "DeleteDataset, a datasetId past the length its grammar bounds",
            method: "DELETE",
            uri: format!("/datasets/{over_long_dataset}"),
            body: None,
            member: "datasetId",
        },
        Addressed {
            case: "GetPaymentManager, a paymentManagerId carrying upper case",
            method: "GET",
            uri: "/payments/managers/BADMANAGER-abcdefghij".to_string(),
            body: None,
            member: "paymentManagerId",
        },
        Addressed {
            case: "GetPaymentConnector, the same parent label beside a well-formed child",
            method: "GET",
            uri: format!(
                "/payments/managers/BADMANAGER-abcdefghij/connectors/{VALID_CONNECTOR_ID}"
            ),
            body: None,
            member: "paymentManagerId",
        },
        Addressed {
            case: "GetPolicyEngineSummary, a policyEngineId carrying upper case in its suffix",
            method: "GET",
            uri: "/policy-engine-summaries/Engine-ABCDEFGHIJ".to_string(),
            body: None,
            member: "policyEngineId",
        },
        Addressed {
            case: "UpdatePolicyEngine, the same member on a PATCH route carrying a body",
            method: "PATCH",
            uri: "/policy-engines/Engine-ABCDEFGHIJ".to_string(),
            body: Some(json!({"description": {"optionalValue": "a description"}})),
            member: "policyEngineId",
        },
        Addressed {
            case: "GetPolicySummary, the child policyId beside a well-formed parent",
            method: "GET",
            uri: format!(
                "/policy-engines/{VALID_POLICY_ENGINE_ID}/policy-summaries/Policy-ABCDEFGHIJ"
            ),
            body: None,
            member: "policyId",
        },
        Addressed {
            case: "GetMemory, a memoryId with a leading digit",
            method: "GET",
            uri: "/memories/1notamemory-abcdefghij/details".to_string(),
            body: None,
            member: "memoryId",
        },
        Addressed {
            case: "GetGateway, a gatewayIdentifier carrying upper case",
            method: "GET",
            uri: "/gateways/BADGATEWAY-abcdefghij/".to_string(),
            body: None,
            member: "gatewayIdentifier",
        },
        Addressed {
            case: "GetHarness, a harnessId carrying no minted suffix",
            method: "GET",
            uri: "/harnesses/1notaharness".to_string(),
            body: None,
            member: "harnessId",
        },
    ]
}

/// The two families whose backend answers the access decision for such a call instead, one row
/// each, sent the same way.
fn access_decided_rows() -> Vec<Addressed> {
    vec![
        Addressed {
            case: "GetAgentRuntime, an agentRuntimeId carrying no minted suffix",
            method: "GET",
            uri: "/runtimes/probe_runtime_from_log_group/".to_string(),
            body: None,
            member: "agentRuntimeId",
        },
        Addressed {
            case: "GetCapacityProvider, a capacityProviderId with a leading digit",
            method: "GET",
            uri: "/capacity-providers/9notaprovider-abcdefghij".to_string(),
            body: None,
            member: "capacityProviderId",
        },
    ]
}

/// RULE: the identifier a route addresses its resource by is refused 400 `ValidationException`,
/// naming that member and the constraint it broke, for the caller this emulator publishes.
#[tokio::test]
async fn an_unnameable_addressing_identifier_is_the_modelled_constraint_refusal() {
    let harness = Harness::new();

    for row in validated_rows() {
        let case = row.case;
        let answer = harness.send(row.method, &row.uri, row.body.as_ref()).await;
        assert_eq!(
            (answer.status, answer.code.as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: expected 400 {VALIDATION_EXCEPTION}, got {} {:?} with {:?}",
            answer.status,
            answer.code,
            answer.message
        );
        assert!(
            answer.message.contains(row.member) && answer.message.contains(CONSTRAINT_CLAUSE),
            "case {case:?}: expected a constraint clause naming {:?}, got {:?}",
            row.member,
            answer.message
        );
        assert!(
            !answer.message.contains(NOT_AUTHORIZED_CLAUSE),
            "case {case:?}: a constraint refusal states no access verdict, got {:?}",
            answer.message
        );
    }
}

/// The same rule at the level of the whole sentence, for one representative family: the clause
/// is the one that family's backend words, and nothing of the access decision survives in it.
#[tokio::test]
async fn the_refusal_states_the_clause_the_serving_backend_words() {
    let harness = Harness::new();
    let answer = harness
        .send("GET", "/configuration-bundles/probenosuffix", None)
        .await;
    let case = "GetConfigurationBundle, a bundleId carrying no minted suffix";
    // `ConfigurationBundleId`'s `@pattern` as this backend publishes it: unanchored, with no
    // echo of the value (`validation_message_rendering.rs` holds both rules and the families
    // they hold for). Source: `smithy_query(query="operation",
    // operation="GetConfigurationBundle")`.
    let expected = "1 validation error detected: Value at 'bundleId' failed to satisfy \
                    constraint: Member must satisfy regular expression pattern: \
                    [a-zA-Z][a-zA-Z0-9-_]{0,99}-[a-zA-Z0-9]{10}";
    assert_eq!(
        answer.message, expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        answer.message
    );
}

/// THE RULE'S BOUNDARY, over the families: the two whose recorded refusal shows the access
/// decision taken first answer that decision for the same caller and the same kind of
/// identifier, with no report about the member at all.
#[tokio::test]
async fn the_families_that_decide_access_first_answer_that_decision() {
    let harness = Harness::new();

    for row in access_decided_rows() {
        let case = row.case;
        let answer = harness.send(row.method, &row.uri, row.body.as_ref()).await;
        assert_eq!(
            (answer.status, answer.code.as_str()),
            (403, ACCESS_DENIED),
            "case {case:?}: expected 403 {ACCESS_DENIED}, got {} {:?} with {:?}",
            answer.status,
            answer.code,
            answer.message
        );
        assert!(
            !answer.message.contains(CONSTRAINT_CLAUSE),
            "case {case:?}: an access refusal states no constraint clause, got {:?}",
            answer.message
        );
    }
}

/// THE RULE'S BOUNDARY, over the caller: the order decides what a caller IAM does not refuse is
/// told, never whether IAM refuses — a principal no readable statement allows is refused 403 for
/// every family alike, and the same principal allowed the namespace is answered the member's
/// clause.
#[tokio::test]
async fn a_caller_with_no_readable_grant_is_refused_for_every_family() {
    let harness = Harness::new();
    harness.given_user();
    harness.given_policy(None);

    let rows = validated_rows();
    for row in &rows {
        let case = row.case;
        let answer = harness
            .send_as(USER_KEY_ID, REGION, row.method, &row.uri, row.body.as_ref())
            .await;
        assert_eq!(
            (answer.status, answer.code.as_str()),
            (403, ACCESS_DENIED),
            "case {case:?}: a principal no statement allows is refused 403 {ACCESS_DENIED}, got \
             {} {:?} with {:?}",
            answer.status,
            answer.code,
            answer.message
        );
    }

    harness.given_policy(Some(&allow(r#""bedrock-agentcore:*""#, r#""*""#)));
    for row in &rows {
        let case = row.case;
        let answer = harness
            .send_as(USER_KEY_ID, REGION, row.method, &row.uri, row.body.as_ref())
            .await;
        assert_eq!(
            (answer.status, answer.code.as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: a principal the policies allow is answered the member's clause, got \
             {} {:?} with {:?}",
            answer.status,
            answer.code,
            answer.message
        );
        assert!(
            answer.message.contains(row.member),
            "case {case:?}: expected a clause naming {:?}, got {:?}",
            row.member,
            answer.message
        );
    }
}

/// THE RULE'S BOUNDARY, over the identifier: one INSIDE its member's format is answered by the
/// operation, which reports the modelled not-found for an identifier naming nothing — the same
/// routes, the same caller, a well-formed identifier.
#[tokio::test]
async fn an_identifier_inside_the_modelled_format_reaches_the_operation() {
    let harness = Harness::new();

    // (case, method, uri) — one well-formed identifier per family, none of which this account
    // holds, over the operations of those families this emulator serves.
    let rows: [(&str, &str, String); 5] = [
        (
            "GetConfigurationBundle on a well-formed bundleId naming nothing",
            "GET",
            "/configuration-bundles/probeBundle-abcdefghij".to_string(),
        ),
        (
            "GetDataset on a well-formed datasetId naming nothing",
            "GET",
            "/datasets/probe-dataset".to_string(),
        ),
        (
            "GetPaymentManager on a well-formed paymentManagerId naming nothing",
            "GET",
            "/payments/managers/probemanager-abcdefghij".to_string(),
        ),
        (
            "GetGateway on a well-formed gatewayIdentifier naming nothing",
            "GET",
            "/gateways/probegateway-abcdefghij/".to_string(),
        ),
        (
            "GetPolicyEngineSummary on a well-formed policyEngineId naming nothing",
            "GET",
            format!("/policy-engine-summaries/{VALID_POLICY_ENGINE_ID}"),
        ),
    ];

    for (case, method, uri) in rows {
        let answer = harness.send(method, &uri, None).await;
        assert_eq!(
            (answer.status, answer.code.as_str()),
            (404, RESOURCE_NOT_FOUND),
            "case {case:?}: expected 404 {RESOURCE_NOT_FOUND}, got {} {:?} with {:?}",
            answer.status,
            answer.code,
            answer.message
        );
    }
}

/// The published credential and the IAM user are two different principals, which the rows above
/// rely on: the table's 400 is the published credential's answer, and the 403 is the user's.
#[tokio::test]
async fn the_two_callers_the_rows_above_use_are_distinct_principals() {
    let harness = Harness::new();
    let user = harness.given_user();
    harness.given_policy(None);
    let ambient =
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::state::ambient_identity().arn;
    assert_ne!(
        user, ambient,
        "case \"the two callers\": the IAM user and the published credential must name two \
         principals, got {user:?} for both"
    );
    assert_ne!(
        USER_KEY_ID, AMBIENT_KEY_ID,
        "case \"the two keys\": the rows sign as two different keys"
    );
}
