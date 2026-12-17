// SPDX-License-Identifier: CC0-1.0

//! The ORDER the self-service registration states the clauses of one constraint refusal in,
//! over the wire, driven exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.SignUp`).
//!
//! The rule under test: **where one submitted value breaks both the `@length` FLOOR and the
//! `@pattern` of the member carrying it, this operation states the FLOOR clause first and the
//! expression clause second** — the order every member of every operation of this endpoint
//! takes but the operation/member pairs whose own refusals are recorded the other way round
//! (`refusal_clause_order_by_operation.rs` holds those), and none of this operation's members
//! is one of them. The refusal itself is a 400 `InvalidParameterException` whose message is
//! the counted envelope `<n> validation errors detected: ` over the clauses joined with `; `.
//!
//! The rows span what the rule generalises over rather than one recorded request: the MEMBER
//! and the shape it targets (`Username` -> `UsernameType`, `ClientId` -> `ClientIdType`, a
//! submitted attribute's `Name` -> `AttributeNameType`, from
//! `smithy_query(query="operation",operation="SignUp")` and
//! `smithy_query(query="shape",shape="UsernameType,ClientIdType,AttributeNameType")`), where
//! that member sits (a top-level member, and a member inside the second element of each of the
//! two attribute lists this operation carries), whether the clause quotes the submitted value
//! at all (the model marks `Username` `@sensitive`, so its clauses state none, while
//! `ClientId`'s is quoted anyway) and how many members one refusal reports at once.
//!
//! The boundary is the other direction of the same bound: the FLOOR is the one requirement
//! lifted ahead of the expression, so a value past its `@length` CEILING and outside its
//! expression is still stated expression-first. Beside it, a registration whose members all
//! sit inside their rules is carried past validation entirely, so the refusals here answer a
//! broken rule and not every request.
//!
//! What is NOT this rule's: which clauses are stated, which member each names, whether
//! each quotes the value and how each requirement is worded, all of which other suites of
//! this crate own (`empty_value_constraint_clause.rs`, `sensitive_member_refusal_values.rs`,
//! `published_constraint_grammar.rs`).
//!
//! What this suite does NOT repeat: the floor-first order over a table of members drawn
//! from MANY operations (`refusal_clause_order_floor_first.rs`), the operation/member pairs
//! recorded the other way round (`refusal_clause_order_by_operation.rs`,
//! `clause_order_states_the_expression_first.rs`), and the order ACROSS members in general
//! (`refusal_clause_order_across_members.rs`, `refusal_clause_order_by_member.rs`). What it
//! adds is the rule over the whole constrained member set of ONE operation — the one the
//! recorded divergence was reported on — including the two list positions and the
//! two-member refusal that operation alone carries.
//!
//! The harness is the one `log_delivery_configuration.rs` builds for this service, reached
//! through the test crate root rather than copied.

use serde_json::{json, Value};

use super::log_delivery_configuration::{call, error_code, error_message, router};

/// The error code every refusal of a bad parameter of this service carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The expression `UsernameType` declares, as a clause of this operation quotes one: the
/// modelled text without the whole-value anchors.
const USERNAME_EXPRESSION: &str = r"[\p{L}\p{M}\p{S}\p{N}\p{P}]+";

/// The expression `ClientIdType` declares, quoted the same way.
const CLIENT_ID_EXPRESSION: &str = r"[\w+]+";

/// The expression this API publishes for a member naming a user attribute: the text
/// `AttributeNameType` declares (`^[\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r ]+$`,
/// `smithy_query(query="shape",shape="AttributeNameType")`) with the whole-value anchors
/// dropped, as every clause of this service drops them, and without the four whitespace
/// code points it declares beside the five classes — which is the model's own account of
/// what this endpoint holds such a name to.
const ATTRIBUTE_NAME_EXPRESSION: &str = r"[\p{L}\p{M}\p{S}\p{N}\p{P}]+";

/// A `ClientId` inside `ClientIdType`'s `@length` 1..128 and its `^[\w+]+$`, carried by every
/// row whose refused member is another one.
const WELL_FORMED_CLIENT_ID: &str = "1h57kf5cpq17m0eml12EXAMPLE";

/// A `Username` inside `UsernameType`'s own rules.
const WELL_FORMED_USERNAME: &str = "jane.doe";

/// A `Password` inside `PasswordType`'s `@length` 0..256 and its `^[\S]+$`.
const WELL_FORMED_PASSWORD: &str = "Passw0rd!";

/// The envelope the framework states SEVERAL broken constraints in: the count it announces,
/// and the clauses joined the way it joins them, in the order this endpoint states them.
fn validation_errors(clauses: &[String]) -> String {
    format!(
        "{} validation errors detected: {}",
        clauses.len(),
        clauses.join("; ")
    )
}

/// The clause a refused member earns: the value the request carried, the member, the
/// requirement.
fn clause(value: &str, path: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{path}' failed to satisfy constraint: {requirement}")
}

/// The clause a refused member whose value this service WITHHOLDS earns: the member and the
/// requirement, and no value at all.
fn withheld_clause(path: &str, requirement: &str) -> String {
    format!("Value at '{path}' failed to satisfy constraint: {requirement}")
}

/// The requirement half of a `@pattern` clause.
fn must_match(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// The requirement half of a length MINIMUM clause.
fn at_least(bound: usize) -> String {
    format!("Member must have length greater than or equal to {bound}")
}

/// The requirement half of a length MAXIMUM clause.
fn at_most(bound: usize) -> String {
    format!("Member must have length less than or equal to {bound}")
}

/// One row: a registration whose refusal carries two clauses about one member, and the whole
/// message those clauses are stated in.
struct Row {
    case: &'static str,
    body: Value,
    expected: String,
}

/// Drive each row through the router and hold its refusal to the whole message it states.
async fn refused(rows: Vec<Row>) {
    let router = router();
    for row in rows {
        let (status, payload) = call(&router, "SignUp", &row.body).await;
        assert_eq!(
            (status, error_code(&payload)),
            (400, INVALID_PARAMETER),
            "case {:?}: expected a 400 {INVALID_PARAMETER}, got {status} with {payload}",
            row.case
        );
        let message = error_message(&payload);
        assert_eq!(
            message, row.expected,
            "case {:?}: expected {:?}, got {message:?}",
            row.case, row.expected
        );
    }
}

#[tokio::test]
async fn a_registrations_length_floor_clause_precedes_the_expression_the_value_also_broke() {
    refused(vec![
        Row {
            case: "a username submitted empty, whose member the model marks, so neither of \
                   its clauses quotes a value",
            body: json!({
                "ClientId": WELL_FORMED_CLIENT_ID,
                "Username": "",
                "Password": WELL_FORMED_PASSWORD,
            }),
            expected: validation_errors(&[
                withheld_clause("username", &at_least(1)),
                withheld_clause("username", &must_match(USERNAME_EXPRESSION)),
            ]),
        },
        Row {
            case: "an app client id submitted empty, whose value this endpoint quotes though \
                   the model marks the member",
            body: json!({
                "ClientId": "",
                "Username": WELL_FORMED_USERNAME,
                "Password": WELL_FORMED_PASSWORD,
            }),
            expected: validation_errors(&[
                clause("", "clientId", &at_least(1)),
                clause("", "clientId", &must_match(CLIENT_ID_EXPRESSION)),
            ]),
        },
        Row {
            case: "an attribute name submitted empty in the SECOND submitted user attribute, \
                   so the member sits inside a list element",
            body: json!({
                "ClientId": WELL_FORMED_CLIENT_ID,
                "Username": WELL_FORMED_USERNAME,
                "Password": WELL_FORMED_PASSWORD,
                "UserAttributes": [
                    { "Name": "email", "Value": "jane@example.com" },
                    { "Name": "", "Value": "unnamed" },
                ],
            }),
            expected: validation_errors(&[
                clause("", "userAttributes.2.member.name", &at_least(1)),
                clause(
                    "",
                    "userAttributes.2.member.name",
                    &must_match(ATTRIBUTE_NAME_EXPRESSION),
                ),
            ]),
        },
        Row {
            case: "an attribute name submitted empty in the SECOND submitted validation \
                   datum, the other list this operation carries",
            body: json!({
                "ClientId": WELL_FORMED_CLIENT_ID,
                "Username": WELL_FORMED_USERNAME,
                "Password": WELL_FORMED_PASSWORD,
                "ValidationData": [
                    { "Name": "source", "Value": "console" },
                    { "Name": "", "Value": "unnamed" },
                ],
            }),
            expected: validation_errors(&[
                clause("", "validationData.2.member.name", &at_least(1)),
                clause(
                    "",
                    "validationData.2.member.name",
                    &must_match(ATTRIBUTE_NAME_EXPRESSION),
                ),
            ]),
        },
    ])
    .await;
}

#[tokio::test]
async fn each_reported_members_own_two_clauses_stay_together_and_floor_first() {
    // Two members of one registration broken at once: each member's floor still leads its own
    // expression, and the member whose clauses quote a value leads the member whose clauses
    // quote none.
    refused(vec![Row {
        case: "an empty app client id beside an empty username",
        body: json!({
            "ClientId": "",
            "Username": "",
            "Password": WELL_FORMED_PASSWORD,
        }),
        expected: validation_errors(&[
            clause("", "clientId", &at_least(1)),
            clause("", "clientId", &must_match(CLIENT_ID_EXPRESSION)),
            withheld_clause("username", &at_least(1)),
            withheld_clause("username", &must_match(USERNAME_EXPRESSION)),
        ]),
    }])
    .await;
}

#[tokio::test]
async fn a_value_past_its_ceiling_keeps_the_expression_clause_first() {
    // The lift is the FLOOR's alone: the other direction of the same `@length` bound stays
    // behind the expression, so the order is not "length before pattern" but "floor before
    // pattern".
    //
    // 140 characters, past `UsernameType`'s ceiling of 128, and carrying spaces, which none of
    // the expression's classes admits.
    let over_long_username = "a ".repeat(70);
    // 36 characters, past `AttributeNameType`'s ceiling of 32, and carrying a space too.
    let over_long_attribute_name = "a ".repeat(18);

    refused(vec![
        Row {
            case: "a username past its ceiling and outside its expression",
            body: json!({
                "ClientId": WELL_FORMED_CLIENT_ID,
                "Username": over_long_username,
                "Password": WELL_FORMED_PASSWORD,
            }),
            expected: validation_errors(&[
                withheld_clause("username", &must_match(USERNAME_EXPRESSION)),
                withheld_clause("username", &at_most(128)),
            ]),
        },
        Row {
            case: "an attribute name past its ceiling and outside its expression, inside the \
                   first submitted attribute",
            body: json!({
                "ClientId": WELL_FORMED_CLIENT_ID,
                "Username": WELL_FORMED_USERNAME,
                "Password": WELL_FORMED_PASSWORD,
                "UserAttributes": [
                    { "Name": over_long_attribute_name.clone(), "Value": "spaced" },
                ],
            }),
            expected: validation_errors(&[
                clause(
                    &over_long_attribute_name,
                    "userAttributes.1.member.name",
                    &must_match(ATTRIBUTE_NAME_EXPRESSION),
                ),
                clause(
                    &over_long_attribute_name,
                    "userAttributes.1.member.name",
                    &at_most(32),
                ),
            ]),
        },
    ])
    .await;
}

#[tokio::test]
async fn a_registration_inside_every_rule_is_carried_past_validation() {
    // The refusals above answer a broken rule and not every request: the same members, with
    // values inside both their floor and their expression, reach the handler, which answers
    // for the app client the registration named rather than for the shape of its values.
    let case = "a registration whose every member sits inside its rules";
    let router = router();
    let (status, payload) = call(
        &router,
        "SignUp",
        &json!({
            "ClientId": WELL_FORMED_CLIENT_ID,
            "Username": WELL_FORMED_USERNAME,
            "Password": WELL_FORMED_PASSWORD,
            "SecretHash": "c2VjcmV0SGFzaA==",
            "UserAttributes": [{ "Name": "email", "Value": "jane@example.com" }],
            "ValidationData": [{ "Name": "source", "Value": "console" }],
        }),
    )
    .await;
    // The handler answers for the app client this registration named, which no pool of this
    // emulator holds — so the request was carried past validation rather than refused for the
    // shape of its values.
    assert_eq!(
        (status, error_code(&payload)),
        (400, "ResourceNotFoundException"),
        "case {case:?}: expected a 400 ResourceNotFoundException, got {status} with {payload}"
    );
    let message = error_message(&payload);
    let expected = format!("User pool client {WELL_FORMED_CLIENT_ID} does not exist.");
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
}
