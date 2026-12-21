// SPDX-License-Identifier: CC0-1.0

//! End-to-end suite for what a 400 `ValidationException` CARRIES, in the two
//! places this service fills one in.
//!
//! 1. A request that broke a constraint the MODEL declares is refused at the
//!    boundary, before any handler runs, and the sentence that refusal states
//!    addresses the offending member as a JSON pointer rooted at the request
//!    body, terminates the count with a period, and states nothing of the value
//!    that was submitted.
//! 2. Policy content a `STRICT` store's SCHEMA refuses reports ONE `fieldList`
//!    entry per diagnostic the Cedar validator raised about it — not just the
//!    first — so a client that reads the whole diagnostic set sees every problem
//!    with the policy at once.
//!
//! Every assertion goes over the wire through the same router the emulator binary
//! serves, reusing the harness in [`crate::harness`].

use serde_json::{json, Value};
use service_com_amazonaws_verifiedpermissions_verifiedpermissions::ops::INVALID_INPUT_MESSAGE;

use crate::harness::{
    call, error_code, fault_message, field_list, ok, router, store_with_mode, user_pool_arn,
    SIGNING_REGION,
};
use crate::schema::photo_app_schema;

// ---------------------------------------------------------------------------
// 1. The boundary refusal's sentence
// ---------------------------------------------------------------------------

/// `CognitoUserPoolConfiguration$userPoolArn`'s `@pattern`, as the model writes
/// it — anchors included (`smithy_query(query="shape",
/// shape="CognitoUserPoolConfiguration")`).
const USER_POOL_ARN_PATTERN: &str =
    r"^arn:[a-zA-Z0-9-]+:cognito-idp:(([a-zA-Z0-9-]+:\d{12}:userpool/[\w-]+_[0-9a-zA-Z]+))$";

/// `OpenIdConnectConfiguration$issuer`'s `@pattern`
/// (`smithy_query(query="shape", shape="OpenIdConnectConfiguration")`).
const ISSUER_PATTERN: &str = r"^https://.*$";

/// `UserPoolArn`'s `@length` maximum (`smithy_query(query="shape",
/// shape="CognitoUserPoolConfiguration")`).
const USER_POOL_ARN_MAX_LENGTH: usize = 255;

/// A well-formed Cognito user pool ARN that is `bytes` long, reached by padding
/// the POOL ID — so the only constraint such a value can break is the length
/// maximum, never the pattern.
fn user_pool_arn_of(bytes: usize) -> String {
    let base = user_pool_arn("us-east-1", "us-east-1_");
    format!(
        "{base}{}",
        "a".repeat(bytes.saturating_sub(base.chars().count()))
    )
}

/// The clause one broken constraint states when the PRE-HANDLER walk judged the
/// member: the member as a JSON pointer, the requirement it failed, and nothing of
/// the submitted value.
fn clause(pointer: &str, requirement: &str) -> String {
    format!("Value at '{pointer}' failed to satisfy constraint: {requirement}")
}

/// The clause a `@sensitive` member states when THIS SERVICE judged it: the
/// LENGTH the submitted value had in place of the value it may not echo, and the
/// member's whole declared range.
///
/// Every row that reaches this carried an EMPTY value, so the length is 0; the
/// range is the one the member the pointer names declares
/// (`smithy_query(query="shape", shape="EntityIdentifier")`: `entityType`
/// `@length` 1..200, `entityId` `@length` 1..612).
fn empty_entity_member(pointer: &str) -> String {
    let max = if pointer.ends_with("/entityId") {
        612
    } else {
        200
    };
    format!(
        "Value with length 0 at '{pointer}' failed to satisfy constraint: \
         Member must have length between 1 and {max}, inclusive"
    )
}

/// The clause a tag value past its maximum states — a member the pre-handler walk
/// still judges, so the subject names no value and the requirement states the one
/// bound that walk reports.
fn too_long_tag_value(pointer: &str) -> String {
    clause(
        pointer,
        &format!("Member must have length less than or equal to {TAG_VALUE_MAX_LENGTH}"),
    )
}

/// `TagValue`'s modelled length maximum, as the model writes it
/// (`smithy_query(query="shape", shape="TagMap")`: value `length 0..256`).
const TAG_VALUE_MAX_LENGTH: usize = 256;

/// `PolicyStoreDescription`'s modelled length maximum
/// (`smithy_query(query="shape", shape="PolicyStoreDescription")`: `length 0..150`).
const POLICY_STORE_DESCRIPTION_MAX_LENGTH: usize = 150;

/// `EntityIdentifier$entityType`'s modelled `@length` minimum is 1
/// (`smithy_query(query="shape", shape="EntityIdentifier")`), and an
/// `AttributeValue` can carry an `entityIdentifier` — so an attribute value whose
/// entity type is empty is refused by a constraint the model declares, from
/// INSIDE the map entry that carries it.
fn entity_identifier_without_a_type() -> Value {
    json!({ "entityIdentifier": { "entityType": "", "entityId": "alice" } })
}

/// One well-formed entity item carrying nothing but its identifier.
fn entity(id: &str) -> Value {
    json!({ "identifier": { "entityType": "PhotoApp::Photo", "entityId": id } })
}

/// A well-formed `IsAuthorized` request against `store`, carrying `payload`
/// under the member `name` (`context` or `entities`) — everything the call needs
/// to be evaluated, so the only thing a refusal can be about is that payload.
fn is_authorized(store: &str, name: &str, payload: Value) -> Value {
    let mut request = json!({
        "policyStoreId": store,
        "principal": { "entityType": "PhotoApp::User", "entityId": "alice" },
        "action": { "actionType": "PhotoApp::Action", "actionId": "viewPhoto" },
        "resource": { "entityType": "PhotoApp::Photo", "entityId": "vacation" },
    });
    request[name] = payload;
    request
}

/// One row of the pointer table: what a failing assertion calls it, the operation
/// it is sent to, the request itself, the pointer the clause must name, and the
/// clause it must state for that pointer.
type PointerCase = (
    &'static str,
    &'static str,
    Value,
    &'static str,
    fn(&str) -> String,
);

/// RULE: a pointer segment for a step from a collection into one of its elements
/// spells the element the way the request body addresses it, decided by the TYPE
/// the model declares for that collection and never by how the segment reads: an
/// element of a LIST is named by its own 0-based position (RFC 6901), and an entry
/// of a MAP by the key the caller sent — all digits or not — with `~` and `/`
/// escaped. So every reported pointer resolves against the body that was sent,
/// which is the one property `ValidationExceptionField$path` exists to have.
///
/// The rows span which kind of collection the step enters (a map whose values are
/// scalar, a map whose values are structured, a list, a list inside a map entry, a
/// map inside a map entry, a map inside a list element), how the key READS (an
/// all-digit year, `1`, `0`, digits with a leading zero, a word, a key holding
/// both characters a pointer escapes), which operation and member carries the map
/// (`TagResource$tags`, `CreatePolicyStore$tags`, an authorization request's
/// `context.contextMap`, an entity's `attributes` and `tags`, a Cedar `record`
/// nested in an attribute value), and the constraint class that was broken (a
/// length maximum, a length minimum).
#[tokio::test]
async fn a_refusal_names_a_collection_element_the_way_the_request_body_addresses_it() {
    let router = router();
    let store_id = store_with_mode(&router, "OFF").await;
    let arn = ok(
        &router,
        "CreatePolicyStore",
        &json!({ "validationSettings": { "mode": "OFF" } }),
    )
    .await["arn"]
        .as_str()
        .expect("arn is required on the CreatePolicyStore response")
        .to_string();
    let over_long_value = "v".repeat(TAG_VALUE_MAX_LENGTH + 1);

    // (case, operation, request, the pointer the clause must name, the clause it
    //  must state for that pointer)
    let cases: Vec<PointerCase> = vec![
        (
            // The member the issue names. A tag map's values are SCALAR, so the
            // walk spells an entry's path with the key and no collection step —
            // this row pins that spelling rather than changing it.
            "an all-digit key on a tag map",
            "TagResource",
            json!({ "resourceArn": arn, "tags": { "2024": over_long_value } }),
            "/tags/2024",
            too_long_tag_value,
        ),
        (
            // The one key a 1-based count would renumber to the first element.
            "the key 1 on a tag map",
            "TagResource",
            json!({ "resourceArn": arn, "tags": { "1": over_long_value } }),
            "/tags/1",
            too_long_tag_value,
        ),
        (
            "the key 0 on a tag map",
            "TagResource",
            json!({ "resourceArn": arn, "tags": { "0": over_long_value } }),
            "/tags/0",
            too_long_tag_value,
        ),
        (
            "digits with a leading zero on a tag map",
            "TagResource",
            json!({ "resourceArn": arn, "tags": { "007": over_long_value } }),
            "/tags/007",
            too_long_tag_value,
        ),
        (
            "a word key on a tag map",
            "TagResource",
            json!({ "resourceArn": arn, "tags": { "env": over_long_value } }),
            "/tags/env",
            too_long_tag_value,
        ),
        (
            // The same member name on a different operation's map.
            "an all-digit key on a create's tag map",
            "CreatePolicyStore",
            json!({
                "validationSettings": { "mode": "OFF" },
                "tags": { "2024": over_long_value },
            }),
            "/tags/2024",
            too_long_tag_value,
        ),
        (
            // A map whose VALUES are structured, so the refusal is reported from
            // inside the entry and the clause addresses a member reached THROUGH
            // it — the step a key that reads like a position is spelled by.
            "an all-digit key on an authorization request's context map",
            "IsAuthorized",
            is_authorized(
                &store_id,
                "context",
                json!({ "contextMap": { "2024": entity_identifier_without_a_type() } }),
            ),
            "/context/contextMap/2024/entityIdentifier/entityType",
            empty_entity_member,
        ),
        (
            // The one key a 1-based count would renumber to the first element.
            "the key 1 on a context map",
            "IsAuthorized",
            is_authorized(
                &store_id,
                "context",
                json!({ "contextMap": { "1": entity_identifier_without_a_type() } }),
            ),
            "/context/contextMap/1/entityIdentifier/entityType",
            empty_entity_member,
        ),
        (
            // A word key: the spelling that was always kept, so the rows that
            // keep a digit key and this one are the same shape.
            "a word key on a context map",
            "IsAuthorized",
            is_authorized(
                &store_id,
                "context",
                json!({ "contextMap": { "tenant": entity_identifier_without_a_type() } }),
            ),
            "/context/contextMap/tenant/entityIdentifier/entityType",
            empty_entity_member,
        ),
        (
            // Both characters a pointer segment gives a meaning of its own.
            "a context-map key holding the two characters a pointer escapes",
            "IsAuthorized",
            is_authorized(
                &store_id,
                "context",
                json!({ "contextMap": { "a/b~c": entity_identifier_without_a_type() } }),
            ),
            "/context/contextMap/a~1b~0c/entityIdentifier/entityType",
            empty_entity_member,
        ),
        (
            // A map inside a map entry: two keyed steps in one pointer.
            "an all-digit field name of a record nested in a context value",
            "IsAuthorized",
            is_authorized(
                &store_id,
                "context",
                json!({ "contextMap": {
                    "42": { "record": { "7": entity_identifier_without_a_type() } } } }),
            ),
            "/context/contextMap/42/record/7/entityIdentifier/entityType",
            empty_entity_member,
        ),
        (
            // A LIST inside a map entry: the key is kept and the element is
            // renumbered, in the same pointer.
            "the second element of a set inside a context-map entry",
            "IsAuthorized",
            is_authorized(
                &store_id,
                "context",
                json!({ "contextMap": { "5": { "set": [
                    { "string": "first" },
                    entity_identifier_without_a_type(),
                ] } } }),
            ),
            "/context/contextMap/5/set/1/entityIdentifier/entityType",
            empty_entity_member,
        ),
        (
            // A map inside a LIST element: the element is renumbered and the
            // attribute name is kept.
            "an all-digit attribute name on the second entity of a list",
            "IsAuthorized",
            is_authorized(
                &store_id,
                "entities",
                json!({ "entityList": [
                    entity("first"),
                    {
                        "identifier": { "entityType": "PhotoApp::Photo", "entityId": "second" },
                        "attributes": { "2024": entity_identifier_without_a_type() },
                    },
                ] }),
            ),
            "/entities/entityList/1/attributes/2024/entityIdentifier/entityType",
            empty_entity_member,
        ),
        (
            // The same rule on an entity's Cedar TAG map, whose values are a
            // different union of the same shape.
            "an all-digit tag name on an entity of a list",
            "IsAuthorized",
            is_authorized(
                &store_id,
                "entities",
                json!({ "entityList": [
                    {
                        "identifier": { "entityType": "PhotoApp::Photo", "entityId": "only" },
                        "tags": { "2024": entity_identifier_without_a_type() },
                    },
                ] }),
            ),
            "/entities/entityList/0/tags/2024/entityIdentifier/entityType",
            empty_entity_member,
        ),
        (
            // The other side of the rule: a plain list element, which a pointer
            // numbers from 0.
            "a member inside the third element of a list",
            "BatchIsAuthorized",
            json!({
                "policyStoreId": store_id,
                "requests": [
                    {
                        "principal": { "entityType": "PhotoApp::User", "entityId": "alice" },
                        "action": { "actionType": "PhotoApp::Action", "actionId": "viewPhoto" },
                        "resource": { "entityType": "PhotoApp::Photo", "entityId": "vacation" },
                    },
                    {
                        "principal": { "entityType": "PhotoApp::User", "entityId": "bob" },
                        "action": { "actionType": "PhotoApp::Action", "actionId": "viewPhoto" },
                        "resource": { "entityType": "PhotoApp::Photo", "entityId": "vacation" },
                    },
                    {
                        "principal": { "entityType": "PhotoApp::User", "entityId": "" },
                        "action": { "actionType": "PhotoApp::Action", "actionId": "viewPhoto" },
                        "resource": { "entityType": "PhotoApp::Photo", "entityId": "vacation" },
                    },
                ],
            }),
            "/requests/2/principal/entityId",
            empty_entity_member,
        ),
    ];

    for (case, operation, request, pointer, expected_clause) in cases {
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(status, 400, "case {case:?}: expected HTTP 400, got {body}");
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected the ValidationException code, got {body}"
        );
        let expected = format!("1 validation error detected. {}", expected_clause(pointer));
        let stated = fault_message(&body);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected message {expected:?}, got {stated:?}"
        );
        // "The path to the specific element": resolved against the body that was
        // sent, the pointer must land on a member that body really has.
        assert!(
            request.pointer(pointer).is_some(),
            "case {case:?}: the reported pointer {pointer:?} does not resolve against the \
             request body that was sent"
        );
    }
}

/// RULE: a request that broke a constraint the model declares is refused 400
/// `ValidationException`, and the message is
/// `N validation error(s) detected. <clause>; …` — a PERIOD after the count, each
/// clause naming its member as a slash-delimited JSON pointer rooted at the
/// request body, and no clause echoing the value that was submitted.
///
/// The rows span the operations, the depth the offending member sits at (top
/// level, inside a union arm, inside the second element of a list), the
/// constraint class that was broken (a pattern, a length maximum, a length
/// minimum, an absent required member), and WHICH judgement refused it — the
/// pre-handler walk, or this service's own for a member whose value it may not
/// echo.
#[tokio::test]
async fn a_boundary_refusal_addresses_the_member_as_a_pointer_and_withholds_the_value() {
    let router = router();
    let store_id = store_with_mode(&router, "OFF").await;
    let over_long_arn = user_pool_arn_of(USER_POOL_ARN_MAX_LENGTH + 1);

    // (case, operation, request, expected message, the submitted value the
    //  message must NOT echo)
    let cases: Vec<(&str, &str, Value, String, Option<&str>)> = vec![
        (
            // The recorded case: an ARN that is not a user pool ARN at all.
            "a pattern broken by a member inside a union arm",
            "CreateIdentitySource",
            json!({
                "policyStoreId": store_id,
                "configuration": { "cognitoUserPoolConfiguration": {
                    "userPoolArn": "arn:aws:s3:::not-a-user-pool-us-west-2" } },
            }),
            format!(
                "1 validation error detected. {}",
                clause(
                    "/configuration/cognitoUserPoolConfiguration/userPoolArn",
                    &format!(
                        "Member must satisfy regular expression pattern: {USER_POOL_ARN_PATTERN}"
                    ),
                )
            ),
            Some("arn:aws:s3:::not-a-user-pool-us-west-2"),
        ),
        (
            // The same rule on the OTHER arm of the same union, so the pointer
            // follows the arm the request carried rather than one arm's names.
            "a pattern broken by a member inside the other union arm",
            "CreateIdentitySource",
            json!({
                "policyStoreId": store_id,
                "principalEntityType": "PhotoApp::User",
                "configuration": { "openIdConnectConfiguration": {
                    "issuer": "http://idp.example.com",
                    "tokenSelection": { "identityTokenOnly": {} } } },
            }),
            format!(
                "1 validation error detected. {}",
                clause(
                    "/configuration/openIdConnectConfiguration/issuer",
                    &format!("Member must satisfy regular expression pattern: {ISSUER_PATTERN}"),
                )
            ),
            Some("http://idp.example.com"),
        ),
        (
            // A length MAXIMUM, on a value that satisfies the pattern: only its
            // size is wrong, so the clause states the size requirement.
            "a length maximum broken by a member inside a union arm",
            "CreateIdentitySource",
            json!({
                "policyStoreId": store_id,
                "configuration": { "cognitoUserPoolConfiguration": {
                    "userPoolArn": over_long_arn } },
            }),
            format!(
                "1 validation error detected. {}",
                clause(
                    "/configuration/cognitoUserPoolConfiguration/userPoolArn",
                    &format!(
                        "Member must have length less than or equal to {USER_POOL_ARN_MAX_LENGTH}"
                    ),
                )
            ),
            Some(over_long_arn.as_str()),
        ),
        (
            // A length MINIMUM, on a top-level member the pre-handler walk still
            // judges: the entity type an identity source maps its principals to.
            "a length minimum broken by a top-level member",
            "CreateIdentitySource",
            json!({
                "policyStoreId": store_id,
                "principalEntityType": "",
                "configuration": { "cognitoUserPoolConfiguration": {
                    "userPoolArn": user_pool_arn("us-east-1", "us-east-1_1a2b3c4d5") } },
            }),
            format!(
                "1 validation error detected. {}",
                clause(
                    "/principalEntityType",
                    "Member must have length greater than or equal to 1",
                )
            ),
            None,
        ),
        (
            // An absent required member: the same envelope and the same pointer
            // form, with the requirement AWS states for absence.
            "a required top-level member absent from the request",
            "CreatePolicyStore",
            json!({}),
            format!(
                "1 validation error detected. {}",
                clause("/validationSettings", "Member must not be null")
            ),
            None,
        ),
        (
            // A member inside the SECOND element of a list: the pointer names
            // the element's own 0-based position, with no `member` step. The
            // member is `@sensitive`, so THIS SERVICE judges it and the clause
            // reports the length it measured and the whole declared range.
            "a length minimum broken inside the second element of a list",
            "BatchIsAuthorized",
            json!({
                "policyStoreId": store_id,
                "requests": [
                    {
                        "principal": { "entityType": "PhotoApp::User", "entityId": "alice" },
                        "action": { "actionType": "PhotoApp::Action", "actionId": "viewPhoto" },
                        "resource": { "entityType": "PhotoApp::Photo", "entityId": "vacation" },
                    },
                    {
                        "principal": { "entityType": "PhotoApp::User", "entityId": "" },
                        "action": { "actionType": "PhotoApp::Action", "actionId": "viewPhoto" },
                        "resource": { "entityType": "PhotoApp::Photo", "entityId": "vacation" },
                    },
                ],
            }),
            format!(
                "1 validation error detected. {}",
                empty_entity_member("/requests/1/principal/entityId")
            ),
            None,
        ),
    ];

    for (case, operation, request, expected, withheld) in cases {
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(status, 400, "case {case:?}: expected HTTP 400, got {body}");
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected the ValidationException code, got {body}"
        );
        let stated = fault_message(&body);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected message {expected:?}, got {stated:?}"
        );
        if let Some(value) = withheld {
            assert!(
                !stated.contains(value),
                "case {case:?}: expected the submitted value to be withheld, got {stated:?}"
            );
        }
    }
}

/// RULE (the same one, on a request that broke TWO constraints): the count is
/// pluralised and still followed by a period, and the message carries one clause
/// per violation, each addressing its own member as a pointer.
#[tokio::test]
async fn a_boundary_refusal_states_one_clause_per_broken_constraint() {
    let router = router();
    // Two members the pre-handler walk still judges, broken at once: the store's
    // own description past its maximum, and a tag value past its own.
    let (status, body) = call(
        &router,
        "CreatePolicyStore",
        &json!({
            "validationSettings": { "mode": "OFF" },
            "description": "d".repeat(POLICY_STORE_DESCRIPTION_MAX_LENGTH + 1),
            "tags": { "env": "t".repeat(TAG_VALUE_MAX_LENGTH + 1) },
        }),
    )
    .await;
    assert_eq!(status, 400, "expected HTTP 400, got {body}");
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "expected the ValidationException code, got {body}"
    );
    let stated = fault_message(&body);
    assert!(
        stated.starts_with("2 validation errors detected. "),
        "expected the plural envelope terminated with a period, got {stated:?}"
    );
    for (pointer, requirement) in [
        (
            "/description",
            format!(
                "Member must have length less than or equal to \
                 {POLICY_STORE_DESCRIPTION_MAX_LENGTH}"
            ),
        ),
        (
            "/tags/env",
            format!("Member must have length less than or equal to {TAG_VALUE_MAX_LENGTH}"),
        ),
    ] {
        let expected = clause(pointer, &requirement);
        assert!(
            stated.contains(&expected),
            "expected a clause {expected:?} for {pointer}, got {stated:?}"
        );
    }
    assert!(
        stated.contains("; "),
        "expected the two clauses separated by '; ', got {stated:?}"
    );
}

// ---------------------------------------------------------------------------
// 2. Every reason the schema raised
// ---------------------------------------------------------------------------

/// RULE: a policy the store's SCHEMA refuses in `STRICT` mode is answered with
/// ONE `fieldList` entry per diagnostic the Cedar validator raised about it —
/// every one of them, not only the first — each naming the request member whose
/// content was validated, and a policy the validator raises NOTHING about is
/// stored.
///
/// The rows span the classes of diagnostic the service's own
/// `ValidationException` documentation enumerates (an action id the schema does
/// not declare, entity types it does not declare, an action applied to a
/// principal and resource the schema does not sanction, a condition that can
/// never hold), the operation that validates (policy create, policy update,
/// template create), and HOW MANY diagnostics one policy raises — which is what
/// pins "every reason" rather than "one".
#[tokio::test]
async fn a_strict_schema_refusal_reports_every_reason_cedar_raised() {
    let router = router();
    let store_id = store_with_mode(&router, "STRICT").await;
    ok(
        &router,
        "PutSchema",
        &json!({
            "policyStoreId": store_id,
            "definition": { "cedarJson": photo_app_schema() },
        }),
    )
    .await;

    // A policy the schema sanctions, so the UpdatePolicy row has something to
    // replace — and proof that a policy the validator raises nothing about is
    // stored rather than refused.
    let created = ok(
        &router,
        "CreatePolicy",
        &json!({
            "policyStoreId": store_id,
            "definition": { "static": { "statement":
                "permit(principal == PhotoApp::User::\"alice\", \
                 action == PhotoApp::Action::\"viewPhoto\", \
                 resource == PhotoApp::Photo::\"vacation.jpg\");" } },
        }),
    )
    .await;
    let policy_id = created["policyId"].as_str().unwrap_or_default().to_string();

    // (case, operation, request, the validated member, the fragment each
    //  reported reason must state, in order)
    let cases: Vec<(&str, &str, Value, &str, Vec<&str>)> = vec![
        (
            // The recorded case: Cedar reports BOTH the action id it does not
            // know and the scope that therefore applies to nothing.
            "an action id the schema does not declare",
            "CreatePolicy",
            json!({
                "policyStoreId": store_id,
                "definition": { "static": { "statement":
                    "permit(principal == PhotoApp::User::\"alice\", \
                     action == PhotoApp::Action::\"deletePhoto\", \
                     resource == PhotoApp::Photo::\"vacation.jpg\");" } },
            }),
            "/definition",
            vec![
                "unrecognized action `PhotoApp::Action::\"deletePhoto\"`",
                "unable to find an applicable action given the policy scope constraints",
            ],
        ),
        (
            // Two undeclared entity types raise one reason each, and the scope
            // they leave applies to nothing: three reasons, three entries.
            "two entity types the schema does not declare",
            "CreatePolicy",
            json!({
                "policyStoreId": store_id,
                "definition": { "static": { "statement":
                    "permit(principal == PhotoApp::Ghost::\"g\", \
                     action == PhotoApp::Action::\"viewPhoto\", \
                     resource == PhotoApp::Album::\"a\");" } },
            }),
            "/definition",
            vec![
                "unrecognized entity type `PhotoApp::Ghost`",
                "unrecognized entity type `PhotoApp::Album`",
                "unable to find an applicable action given the policy scope constraints",
            ],
        ),
        (
            // An action the schema declares, applied to a principal and a
            // resource it does not sanction for that action.
            "an action applied to a principal and resource the schema does not sanction",
            "CreatePolicy",
            json!({
                "policyStoreId": store_id,
                "definition": { "static": { "statement":
                    "permit(principal == PhotoApp::Photo::\"vacation.jpg\", \
                     action == PhotoApp::Action::\"viewPhoto\", \
                     resource == PhotoApp::User::\"alice\");" } },
            }),
            "/definition",
            vec!["unable to find an applicable action given the policy scope constraints"],
        ),
        (
            // A condition that can never hold: the policy could never affect a
            // decision, which is its own reason.
            "a condition that always evaluates to false",
            "CreatePolicy",
            json!({
                "policyStoreId": store_id,
                "definition": { "static": { "statement":
                    "permit(principal == PhotoApp::User::\"alice\", \
                     action == PhotoApp::Action::\"viewPhoto\", \
                     resource == PhotoApp::Photo::\"vacation.jpg\") \
                     when { 1 == 2 };" } },
            }),
            "/definition",
            vec!["policy is impossible"],
        ),
        (
            // The same rule on the UPDATE path: only the action changes, so the
            // schema is what refuses the replacement.
            "an update whose action the schema does not declare",
            "UpdatePolicy",
            json!({
                "policyStoreId": store_id,
                "policyId": policy_id,
                "definition": { "static": { "statement":
                    "permit(principal == PhotoApp::User::\"alice\", \
                     action == PhotoApp::Action::\"deletePhoto\", \
                     resource == PhotoApp::Photo::\"vacation.jpg\");" } },
            }),
            "/definition",
            vec![
                "unrecognized action `PhotoApp::Action::\"deletePhoto\"`",
                "unable to find an applicable action given the policy scope constraints",
            ],
        ),
        (
            // And on a policy TEMPLATE, which the same validation covers — at
            // the member whose content a template operation validates.
            "a template whose action the schema does not declare",
            "CreatePolicyTemplate",
            json!({
                "policyStoreId": store_id,
                "statement": "permit(principal == ?principal, \
                              action == PhotoApp::Action::\"deletePhoto\", \
                              resource == PhotoApp::Photo::\"vacation.jpg\");",
            }),
            "/template/statement",
            vec![
                "unrecognized action `PhotoApp::Action::\"deletePhoto\"`",
                "unable to find an applicable action given the policy scope constraints",
            ],
        ),
    ];

    for (case, operation, request, path, fragments) in cases {
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(status, 400, "case {case:?}: expected HTTP 400, got {body}");
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected the ValidationException code, got {body}"
        );
        assert_eq!(
            fault_message(&body),
            INVALID_INPUT_MESSAGE,
            "case {case:?}: expected the fixed summary message, got {body}"
        );
        let fields = field_list(&body);
        assert_eq!(
            fields.len(),
            fragments.len(),
            "case {case:?}: expected one fieldList entry per reason ({}), got {fields:?}",
            fragments.len()
        );
        for (index, fragment) in fragments.iter().enumerate() {
            let (stated_path, stated_message) = &fields[index];
            assert_eq!(
                stated_path, path,
                "case {case:?}: expected entry {index} at {path:?}, got {fields:?}"
            );
            assert!(
                stated_message.contains(fragment),
                "case {case:?}: expected entry {index} to state {fragment:?}, got {fields:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// 3. The two sentences a broken member constraint is answered with
// ---------------------------------------------------------------------------

/// One row of the two tables below: what a failing assertion calls it, the
/// operation it is sent to, and the request itself.
struct Refused {
    case: &'static str,
    operation: &'static str,
    request: Value,
}

/// A value of `length` characters, which is all a row varies about a member whose
/// value is never echoed back.
fn value_of(length: usize) -> String {
    "v".repeat(length)
}

/// The requirement half of the clause a member outside its `@length` states: the
/// member's whole declared range.
fn length_requirement(min: usize, max: usize) -> String {
    format!("Member must have length between {min} and {max}, inclusive")
}

/// The requirement half of the clause a member outside its `@pattern` states: the
/// pattern as the model writes it.
fn form_requirement(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// `ActionType`'s `@pattern`, as the model writes it
/// (`smithy_query(query="shape", shape="ActionIdentifier")`).
const ACTION_TYPE_PATTERN: &str = "^Action$|^.+::Action$";

/// A well-formed authorization request against `store`, with `member` replaced by
/// `value` — so the only thing a refusal can be about is that member.
fn authorization_request(store: &str, member: &str, value: Value) -> Value {
    let mut request = json!({
        "policyStoreId": store,
        "principal": { "entityType": "PhotoApp::User", "entityId": "alice" },
        "action": { "actionType": "PhotoApp::Action", "actionId": "viewPhoto" },
        "resource": { "entityType": "PhotoApp::Photo", "entityId": "vacation" },
    });
    request[member] = value;
    request
}

/// RULE: a `@sensitive` member outside its modelled `@length` is refused 400
/// `ValidationException` whose message states the LENGTH the submitted value had
/// — never the value, which such a member may not echo — together with the
/// member's WHOLE declared range, and whose `fieldList` names that member with
/// the same clause.
///
/// The rows span the members this service judges that way (every `clientIds`
/// list and its elements, an entity identifier's type and id, an action
/// identifier's type and id, a static policy's description), the operation that
/// carries them (both writers of an identity source, both writers of a policy,
/// single and batch authorization), which END of the range the value crossed
/// (below the minimum, past the maximum), whether the length measured is a
/// string's characters or a list's entries, and how deep in the request the
/// member sits (top level, inside a union arm, inside a list element, inside the
/// entity store). The positive controls carry a value exactly ON each published
/// bound, which must be accepted.
#[tokio::test]
async fn a_sensitive_member_outside_its_length_reports_that_length_and_names_the_member() {
    let router = router();
    let store_id = store_with_mode(&router, "OFF").await;
    let pool_arn = user_pool_arn(SIGNING_REGION, "us-east-1_1a2b3c4d5");
    // A source to update: `UpdateIdentitySource` resolves the source it names
    // before it reads the configuration, so the update rows need a real one.
    let pool = crate::harness::user_pool(&router, "length-rule-pool").await;
    let source = ok(
        &router,
        "CreateIdentitySource",
        &json!({
            "policyStoreId": store_id,
            "configuration": crate::harness::cognito_provider(
                &user_pool_arn(SIGNING_REGION, &pool),
            ),
        }),
    )
    .await["identitySourceId"]
        .as_str()
        .expect("identitySourceId is required on the CreateIdentitySource response")
        .to_string();
    let policy = ok(
        &router,
        "CreatePolicy",
        &json!({
            "policyStoreId": store_id,
            "definition": { "static": { "statement": "permit(principal, action, resource);" } },
        }),
    )
    .await["policyId"]
        .as_str()
        .expect("policyId is required on the CreatePolicy response")
        .to_string();

    // `ClientId` @length 1..255, `ClientIds` @length 0..1000 entries, `EntityType`
    // @length 1..200, `EntityId` @length 1..612, `ActionType` @length 1..200 and
    // @pattern ^Action$|^.+::Action$, `ActionId` @length 1..512,
    // `StaticPolicyDescription` @length 0..150
    // (`smithy_query(query="shape", shape="ClientIds,EntityIdentifier,
    // ActionIdentifier,StaticPolicyDefinition")`).
    let rows: Vec<(Refused, &str, usize, String)> = vec![
        (
            Refused {
                case: "a client id one character past its maximum, on a create",
                operation: "CreateIdentitySource",
                request: json!({
                    "policyStoreId": store_id,
                    "configuration": { "cognitoUserPoolConfiguration": {
                        "userPoolArn": pool_arn,
                        "clientIds": [value_of(256)] } },
                }),
            },
            "/configuration/cognitoUserPoolConfiguration/clientIds/0",
            256,
            length_requirement(1, 255),
        ),
        (
            Refused {
                case: "an empty client id, below its minimum, in the second position",
                operation: "CreateIdentitySource",
                request: json!({
                    "policyStoreId": store_id,
                    "configuration": { "cognitoUserPoolConfiguration": {
                        "userPoolArn": pool_arn,
                        "clientIds": [value_of(8), ""] } },
                }),
            },
            "/configuration/cognitoUserPoolConfiguration/clientIds/1",
            0,
            length_requirement(1, 255),
        ),
        (
            Refused {
                case: "a client id past its maximum, on the update path",
                operation: "UpdateIdentitySource",
                request: json!({
                    "policyStoreId": store_id,
                    "identitySourceId": source,
                    "updateConfiguration": { "cognitoUserPoolConfiguration": {
                        "userPoolArn": pool_arn,
                        "clientIds": [value_of(256)] } },
                }),
            },
            "/updateConfiguration/cognitoUserPoolConfiguration/clientIds/0",
            256,
            length_requirement(1, 255),
        ),
        (
            Refused {
                case: "a client id past its maximum, on the OIDC token selection",
                operation: "CreateIdentitySource",
                request: json!({
                    "policyStoreId": store_id,
                    "principalEntityType": "PhotoApp::User",
                    "configuration": { "openIdConnectConfiguration": {
                        "issuer": "https://idp.example.com",
                        "tokenSelection": { "identityTokenOnly": {
                            "clientIds": [value_of(256)] } } } },
                }),
            },
            "/configuration/openIdConnectConfiguration/tokenSelection/identityTokenOnly/clientIds/0",
            256,
            length_requirement(1, 255),
        ),
        (
            Refused {
                case: "more client ids than the list may hold",
                operation: "CreateIdentitySource",
                request: json!({
                    "policyStoreId": store_id,
                    "configuration": { "cognitoUserPoolConfiguration": {
                        "userPoolArn": pool_arn,
                        "clientIds": (0..1001).map(|n| json!(format!("client-{n}")))
                            .collect::<Vec<Value>>() } },
                }),
            },
            "/configuration/cognitoUserPoolConfiguration/clientIds",
            1001,
            length_requirement(0, 1000),
        ),
        (
            Refused {
                case: "a principal's entity type past its maximum",
                operation: "IsAuthorized",
                request: authorization_request(
                    &store_id,
                    "principal",
                    json!({ "entityType": value_of(201), "entityId": "alice" }),
                ),
            },
            "/principal/entityType",
            201,
            length_requirement(1, 200),
        ),
        (
            Refused {
                case: "a resource's entity id past its maximum",
                operation: "IsAuthorized",
                request: authorization_request(
                    &store_id,
                    "resource",
                    json!({ "entityType": "PhotoApp::Photo", "entityId": value_of(613) }),
                ),
            },
            "/resource/entityId",
            613,
            length_requirement(1, 612),
        ),
        (
            Refused {
                case: "an action's type past its maximum",
                operation: "IsAuthorized",
                request: authorization_request(
                    &store_id,
                    "action",
                    json!({ "actionType": value_of(201), "actionId": "viewPhoto" }),
                ),
            },
            "/action/actionType",
            201,
            length_requirement(1, 200),
        ),
        (
            Refused {
                case: "an action's id past its maximum",
                operation: "IsAuthorized",
                request: authorization_request(
                    &store_id,
                    "action",
                    json!({ "actionType": "PhotoApp::Action", "actionId": value_of(513) }),
                ),
            },
            "/action/actionId",
            513,
            length_requirement(1, 512),
        ),
        (
            Refused {
                case: "an entity type past its maximum inside the entity store",
                operation: "IsAuthorized",
                request: authorization_request(
                    &store_id,
                    "entities",
                    json!({ "entityList": [
                        { "identifier": { "entityType": "PhotoApp::Photo", "entityId": "first" } },
                        { "identifier": {
                            "entityType": value_of(201), "entityId": "second" } },
                    ] }),
                ),
            },
            "/entities/entityList/1/identifier/entityType",
            201,
            length_requirement(1, 200),
        ),
        (
            Refused {
                case: "an entity id past its maximum on an entity's parent",
                operation: "IsAuthorized",
                request: authorization_request(
                    &store_id,
                    "entities",
                    json!({ "entityList": [
                        {
                            "identifier": {
                                "entityType": "PhotoApp::Photo", "entityId": "only" },
                            "parents": [
                                { "entityType": "PhotoApp::Album", "entityId": "trip" },
                                { "entityType": "PhotoApp::Album",
                                  "entityId": value_of(613) },
                            ],
                        },
                    ] }),
                ),
            },
            "/entities/entityList/0/parents/1/entityId",
            613,
            length_requirement(1, 612),
        ),
        (
            Refused {
                case: "a principal's entity type past its maximum in a batch request",
                operation: "BatchIsAuthorized",
                request: json!({
                    "policyStoreId": store_id,
                    "requests": [
                        {
                            "principal": { "entityType": "PhotoApp::User", "entityId": "alice" },
                            "action": {
                                "actionType": "PhotoApp::Action", "actionId": "viewPhoto" },
                            "resource": {
                                "entityType": "PhotoApp::Photo", "entityId": "vacation" },
                        },
                        {
                            "principal": { "entityType": value_of(201), "entityId": "bob" },
                            "action": {
                                "actionType": "PhotoApp::Action", "actionId": "viewPhoto" },
                            "resource": {
                                "entityType": "PhotoApp::Photo", "entityId": "vacation" },
                        },
                    ],
                }),
            },
            "/requests/1/principal/entityType",
            201,
            length_requirement(1, 200),
        ),
        (
            Refused {
                case: "an action type of a form its pattern does not admit",
                operation: "IsAuthorized",
                request: authorization_request(
                    &store_id,
                    "action",
                    json!({ "actionType": "PhotoApp::Widget", "actionId": "viewPhoto" }),
                ),
            },
            "/action/actionType",
            16,
            form_requirement(ACTION_TYPE_PATTERN),
        ),
        (
            Refused {
                case: "an action type qualified by nothing, which the pattern's \
                       second alternative requires a namespace for",
                operation: "IsAuthorized",
                request: authorization_request(
                    &store_id,
                    "action",
                    json!({ "actionType": "::Action", "actionId": "viewPhoto" }),
                ),
            },
            "/action/actionType",
            8,
            form_requirement(ACTION_TYPE_PATTERN),
        ),
        (
            Refused {
                case: "an action type of the wrong form in a batch request",
                operation: "BatchIsAuthorized",
                request: json!({
                    "policyStoreId": store_id,
                    "requests": [
                        {
                            "principal": { "entityType": "PhotoApp::User", "entityId": "alice" },
                            "action": { "actionType": "PhotoApp::Widget",
                                        "actionId": "viewPhoto" },
                            "resource": {
                                "entityType": "PhotoApp::Photo", "entityId": "vacation" },
                        },
                    ],
                }),
            },
            "/requests/0/action/actionType",
            16,
            form_requirement(ACTION_TYPE_PATTERN),
        ),
        (
            Refused {
                case: "a static policy's description past its maximum, on a create",
                operation: "CreatePolicy",
                request: json!({
                    "policyStoreId": store_id,
                    "definition": { "static": {
                        "statement": "permit(principal, action, resource);",
                        "description": value_of(151) } },
                }),
            },
            "/definition/static/description",
            151,
            length_requirement(0, 150),
        ),
        (
            Refused {
                case: "a static policy's description past its maximum, on an update",
                operation: "UpdatePolicy",
                request: json!({
                    "policyStoreId": store_id,
                    "policyId": policy,
                    "definition": { "static": {
                        "statement": "permit(principal, action, resource);",
                        "description": value_of(151) } },
                }),
            },
            "/definition/static/description",
            151,
            length_requirement(0, 150),
        ),
    ];

    for (row, pointer, length, requirement) in rows {
        let Refused {
            case,
            operation,
            request,
        } = row;
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            status, 400,
            "case {case:?} on {operation}: expected HTTP 400, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?} on {operation}: expected the ValidationException code, got {body}"
        );
        let expected_clause = format!(
            "Value with length {length} at '{pointer}' failed to satisfy constraint: {requirement}"
        );
        let stated = fault_message(&body);
        assert_eq!(
            stated,
            format!("1 validation error detected. {expected_clause}"),
            "case {case:?} on {operation}: expected the clause inside the envelope, got {stated:?}"
        );
        assert_eq!(
            field_list(&body),
            vec![(pointer.to_string(), expected_clause)],
            "case {case:?} on {operation}: expected one fieldList entry naming {pointer:?}, \
             got {body}"
        );
        // "The path to the specific element": the pointer resolves against the
        // body that was sent.
        assert!(
            request.pointer(pointer).is_some(),
            "case {case:?} on {operation}: the reported pointer {pointer:?} does not resolve \
             against the request body that was sent"
        );
    }

    // The published bounds themselves are accepted: a value exactly ON the
    // maximum, for a member measured in characters and for the entry count — and
    // each form the action type's pattern admits, qualified and bare.
    for action_type in ["PhotoApp::Action", "Action"] {
        let admitted = ok(
            &router,
            "IsAuthorized",
            &authorization_request(
                &store_id,
                "action",
                json!({ "actionType": action_type, "actionId": "viewPhoto" }),
            ),
        )
        .await;
        assert!(
            admitted["decision"].is_string(),
            "an action type of the form {action_type:?} must be evaluated, got {admitted}"
        );
    }
    let at_the_maximum = ok(
        &router,
        "IsAuthorized",
        &authorization_request(
            &store_id,
            "principal",
            json!({ "entityType": value_of(200), "entityId": "alice" }),
        ),
    )
    .await;
    assert!(
        at_the_maximum["decision"].is_string(),
        "an entity type exactly at its maximum must be evaluated, got {at_the_maximum}"
    );
    ok(
        &router,
        "CreatePolicy",
        &json!({
            "policyStoreId": store_id,
            "definition": { "static": {
                "statement": "permit(principal, action, resource) when { 1 == 1 };",
                "description": value_of(150) } },
        }),
    )
    .await;
}

/// RULE: a member whose type the model restricts to an identifier alphabet, and
/// whose value breaks that type's own `@length` or `@pattern`, is refused 400
/// `ValidationException` with the FIXED summary `Invalid input` and one
/// `fieldList` entry naming that member — by its member NAME, with the fixed
/// reason `Invalid format.` — whichever operation took it and whichever of the two
/// constraints the value broke.
///
/// The rows span every identifier type this service declares (a policy store, a
/// policy, a policy template, an identity source, a policy store alias), reads and
/// writes, which constraint the value broke (past the maximum, below the minimum,
/// a character the alphabet excludes) and which alphabet excluded it. The positive
/// controls show the same members ADMIT a well-formed value, including the
/// documented `policy-store-alias/<name>` reference form.
#[tokio::test]
async fn an_identifier_outside_its_own_type_is_refused_as_a_format_this_service_does_not_take() {
    let router = router();
    let store_id = store_with_mode(&router, "OFF").await;

    let rows: Vec<(Refused, &str)> = vec![
        (
            Refused {
                case: "a policy store id past its maximum, on a read",
                operation: "GetPolicyStore",
                request: json!({ "policyStoreId": "s".repeat(201) }),
            },
            "policyStoreId",
        ),
        (
            Refused {
                case: "a policy store id carrying a dot, which the alphabet excludes",
                operation: "GetPolicyStore",
                request: json!({ "policyStoreId": "PSEXAMPLE.abcdef" }),
            },
            "policyStoreId",
        ),
        (
            Refused {
                case: "an empty policy store id, below its minimum, on a listing",
                operation: "ListPolicies",
                request: json!({ "policyStoreId": "" }),
            },
            "policyStoreId",
        ),
        (
            Refused {
                case: "a policy store id carrying a space, on a write",
                operation: "PutSchema",
                request: json!({
                    "policyStoreId": "PSEXAMPLE abcdef",
                    "definition": { "cedarJson": "{}" },
                }),
            },
            "policyStoreId",
        ),
        (
            Refused {
                case: "a policy id carrying a space",
                operation: "GetPolicy",
                request: json!({ "policyStoreId": store_id, "policyId": "SP EXAMPLE" }),
            },
            "policyId",
        ),
        (
            Refused {
                case: "an empty policy template id",
                operation: "GetPolicyTemplate",
                request: json!({ "policyStoreId": store_id, "policyTemplateId": "" }),
            },
            "policyTemplateId",
        ),
        (
            Refused {
                case: "an identity source id carrying an underscore, which its own \
                       alphabet excludes",
                operation: "GetIdentitySource",
                request: json!({ "policyStoreId": store_id, "identitySourceId": "IS_EXAMPLE" }),
            },
            "identitySourceId",
        ),
        (
            Refused {
                case: "an alias name carrying a dot, on a create",
                operation: "CreatePolicyStoreAlias",
                request: json!({
                    "policyStoreId": store_id,
                    "aliasName": "policy-store-alias/photos.2024",
                }),
            },
            "aliasName",
        ),
        (
            Refused {
                case: "an alias name past its maximum, on a read",
                operation: "GetPolicyStoreAlias",
                request: json!({ "aliasName": "a".repeat(151) }),
            },
            "aliasName",
        ),
        (
            Refused {
                case: "an alias name carrying a space, on a delete",
                operation: "DeletePolicyStoreAlias",
                request: json!({ "aliasName": "policy-store-alias/two words" }),
            },
            "aliasName",
        ),
    ];

    for (row, member) in rows {
        let Refused {
            case,
            operation,
            request,
        } = row;
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            status, 400,
            "case {case:?} on {operation}: expected HTTP 400, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?} on {operation}: expected the ValidationException code, got {body}"
        );
        assert_eq!(
            fault_message(&body),
            INVALID_INPUT_MESSAGE,
            "case {case:?} on {operation}: expected the fixed summary, got {body}"
        );
        assert_eq!(
            field_list(&body),
            vec![(member.to_string(), "Invalid format.".to_string())],
            "case {case:?} on {operation}: expected one entry naming {member:?}, got {body}"
        );
    }

    // The same members admit a well-formed value: the store id a creation minted,
    // and the documented alias reference form that id can also be addressed by.
    ok(
        &router,
        "GetPolicyStore",
        &json!({ "policyStoreId": store_id }),
    )
    .await;
    ok(
        &router,
        "CreatePolicyStoreAlias",
        &json!({
            "policyStoreId": store_id,
            "aliasName": "policy-store-alias/photos-2024",
        }),
    )
    .await;
    ok(
        &router,
        "GetPolicyStore",
        &json!({ "policyStoreId": "policy-store-alias/photos-2024" }),
    )
    .await;
}
