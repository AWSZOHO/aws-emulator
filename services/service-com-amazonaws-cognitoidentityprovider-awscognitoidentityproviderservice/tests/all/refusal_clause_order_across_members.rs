// SPDX-License-Identifier: CC0-1.0

//! The ORDER a constraint refusal states the clauses of SEVERAL MEMBERS in, over the wire,
//! driven exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: **a refusal states the clauses about the members whose value it
//! QUOTES ahead of the clauses about the members whose value it states nothing of, with the
//! members on each side of that split left in the order the input shape declares them and one
//! member's clauses kept together.** A member's value is stated unless the model marks it
//! `@sensitive` (`sensitive_member_refusal_values.rs` holds that rule), so the split is read
//! off the message itself: the device status update states its device key, whose value it
//! quotes, ahead of its access token, whose value it withholds, though
//! `UpdateDeviceStatusRequest` declares the token first
//! (`smithy_query(query="shape",shape="UpdateDeviceStatusRequest")`).
//!
//! Which clauses a refusal states, which member each names, whether each quotes the submitted
//! value, how each requirement is worded and the order the clauses about ONE member are
//! stated in are not this rule's: they are the ones every other clause of this service carries
//! (`published_constraint_grammar.rs`, `empty_value_constraint_clause.rs`,
//! `sensitive_member_refusal_values.rs`, `refusal_clause_order_by_member.rs`).
//!
//! The rows span what the rule generalises over: WHERE the withheld member sits among the
//! members declared (first, in the middle and already last), HOW MANY members are reported
//! (two and three) and how many clauses each of them earns (one and two), the marked member
//! whose value this API quotes ANYWAY (an app client id, which counts as a member that states
//! its value), two operations that declare the same two members (so the rule is not keyed to
//! one operation), and the boundaries: a refusal all of whose members state their value keeps
//! the declared order, one all of whose members withhold it keeps that order too, and a
//! refusal carrying ONE clause has nothing to order.
//!
//! The harness is the one `log_delivery_configuration.rs` builds for this service, reached
//! through the test crate root rather than copied.

use serde_json::{json, Value};

use super::log_delivery_configuration::{call, error_code, error_message, ok, pool, router};

/// The error code every refusal of a bad parameter of this service carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// A `UserPoolId` inside `UserPoolIdType`'s `@length` 1..55 and its `^[\w-]+_[0-9a-zA-Z]+$`,
/// carried by the rows whose refused members are other ones.
const WELL_FORMED_POOL_ID: &str = "us-east-1_examplepool";

/// A `UserPoolId` inside that `@length` and outside that expression: it carries no separator.
const MALFORMED_POOL_ID: &str = "no-underscore-here";

/// A `DeviceKey` inside `DeviceKeyType`'s `@length` 1..55 and outside its
/// `^[\w-]+_[0-9a-f-]+$`: the suffix carries a letter no hexadecimal digit spells.
const MALFORMED_DEVICE_KEY: &str = "phone_1a2b3c4z";

/// An `AccessToken` outside `TokenModelType`'s `^[A-Za-z0-9-_=.]+$`: it carries spaces. The
/// member is `@sensitive`, so no clause about it states this value.
const MALFORMED_ACCESS_TOKEN: &str = "not a token";

/// An `AccessToken` inside that expression, carried by the row whose refusal states one
/// clause.
const WELL_FORMED_ACCESS_TOKEN: &str = "eyJhbGciOiJSUzI1NiIs.eyJzdWIiOiJqYW5lIn0.c2lnbmF0dXJl";

/// A `Username` inside `UsernameType`'s `@length` 1..128 and outside the expression this
/// endpoint holds it to on the operations below: it carries a space. The member is
/// `@sensitive`.
const MALFORMED_USERNAME: &str = "jane doe";

/// A `ClientId` inside `ClientIdType`'s `@length` 1..128 and outside its `^[\w+]+$`: it
/// carries a space. The model marks the member, and this endpoint quotes its value anyway.
const MALFORMED_CLIENT_ID: &str = "client id";

/// A `SecretHash` outside `SecretHashType`'s `^[\w+=/]+$`, whose member the model marks too.
const MALFORMED_SECRET_HASH: &str = "not a secret hash";

/// The expression `DeviceKeyType` declares, as a clause of this service quotes one: the
/// modelled text without the whole-value anchors.
const DEVICE_KEY_EXPRESSION: &str = r"[\w-]+_[0-9a-f-]+";

/// The expression `TokenModelType` declares, quoted the same way.
const ACCESS_TOKEN_EXPRESSION: &str = r"[A-Za-z0-9-_=.]+";

/// The expression `UserPoolIdType` declares, quoted the same way.
const POOL_ID_EXPRESSION: &str = r"[\w-]+_[0-9a-zA-Z]+";

/// The expression `UsernameType` and `GroupNameType` declare, quoted the same way.
const NAME_EXPRESSION: &str = r"[\p{L}\p{M}\p{S}\p{N}\p{P}]+";

/// The expression `ClientIdType` declares, quoted the same way.
const CLIENT_ID_EXPRESSION: &str = r"[\w+]+";

/// The expression `SecretHashType` declares, quoted the same way.
const SECRET_HASH_EXPRESSION: &str = r"[\w+=/]+";

/// The envelope several broken constraints are stated in: the count, and the clauses joined
/// the way this endpoint joins them.
fn validation_errors(clauses: &[String]) -> String {
    format!(
        "{} validation errors detected: {}",
        clauses.len(),
        clauses.join("; ")
    )
}

/// The envelope ONE broken constraint is stated in.
fn one_validation_error(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The clause a refused member whose value the refusal STATES earns.
fn stated(value: &str, path: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{path}' failed to satisfy constraint: {requirement}")
}

/// The clause a refused member whose value the refusal WITHHOLDS earns: the member and the
/// requirement, and no value at all.
fn withheld(path: &str, requirement: &str) -> String {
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

/// One row: a request breaking a rule of each of several members, and the whole message its
/// refusal is stated in.
struct Row {
    case: &'static str,
    operation: &'static str,
    body: Value,
    expected: String,
}

/// Drive each row through the router and hold its refusal to the whole message it states.
async fn refused(rows: Vec<Row>) {
    let router = router();
    for row in rows {
        let (status, payload) = call(&router, row.operation, &row.body).await;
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
async fn a_clause_that_states_no_value_is_stated_behind_every_clause_that_states_one() {
    refused(vec![
        Row {
            case: "a malformed device key beside a malformed access token, which the model \
                   declares FIRST",
            operation: "UpdateDeviceStatus",
            body: json!({
                "AccessToken": MALFORMED_ACCESS_TOKEN,
                "DeviceKey": MALFORMED_DEVICE_KEY,
            }),
            expected: validation_errors(&[
                stated(
                    MALFORMED_DEVICE_KEY,
                    "deviceKey",
                    &must_match(DEVICE_KEY_EXPRESSION),
                ),
                withheld("accessToken", &must_match(ACCESS_TOKEN_EXPRESSION)),
            ]),
        },
        Row {
            case: "the same two members on another operation that declares them in the same \
                   order: the rule is not one operation's",
            operation: "ConfirmDevice",
            body: json!({
                "AccessToken": MALFORMED_ACCESS_TOKEN,
                "DeviceKey": MALFORMED_DEVICE_KEY,
            }),
            expected: validation_errors(&[
                stated(
                    MALFORMED_DEVICE_KEY,
                    "deviceKey",
                    &must_match(DEVICE_KEY_EXPRESSION),
                ),
                withheld("accessToken", &must_match(ACCESS_TOKEN_EXPRESSION)),
            ]),
        },
        Row {
            case: "a withheld member the model declares BETWEEN two stated ones: the two keep \
                   the order the shape declares them in",
            operation: "AdminUpdateDeviceStatus",
            body: json!({
                "UserPoolId": MALFORMED_POOL_ID,
                "Username": MALFORMED_USERNAME,
                "DeviceKey": MALFORMED_DEVICE_KEY,
            }),
            expected: validation_errors(&[
                stated(
                    MALFORMED_POOL_ID,
                    "userPoolId",
                    &must_match(POOL_ID_EXPRESSION),
                ),
                stated(
                    MALFORMED_DEVICE_KEY,
                    "deviceKey",
                    &must_match(DEVICE_KEY_EXPRESSION),
                ),
                withheld("username", &must_match(NAME_EXPRESSION)),
            ]),
        },
        Row {
            case: "TWO clauses about one withheld member behind the one clause of a stated \
                   member: they stay together, in that member's own order",
            operation: "AdminUpdateDeviceStatus",
            body: json!({
                "UserPoolId": WELL_FORMED_POOL_ID,
                "Username": "",
                "DeviceKey": MALFORMED_DEVICE_KEY,
            }),
            expected: validation_errors(&[
                stated(
                    MALFORMED_DEVICE_KEY,
                    "deviceKey",
                    &must_match(DEVICE_KEY_EXPRESSION),
                ),
                withheld("username", &at_least(1)),
                withheld("username", &must_match(NAME_EXPRESSION)),
            ]),
        },
        Row {
            case: "a withheld member the model declares LAST, where the split changes nothing",
            operation: "AdminGetDevice",
            body: json!({
                "DeviceKey": MALFORMED_DEVICE_KEY,
                "UserPoolId": MALFORMED_POOL_ID,
                "Username": MALFORMED_USERNAME,
            }),
            expected: validation_errors(&[
                stated(
                    MALFORMED_DEVICE_KEY,
                    "deviceKey",
                    &must_match(DEVICE_KEY_EXPRESSION),
                ),
                stated(
                    MALFORMED_POOL_ID,
                    "userPoolId",
                    &must_match(POOL_ID_EXPRESSION),
                ),
                withheld("username", &must_match(NAME_EXPRESSION)),
            ]),
        },
        Row {
            case: "the marked member whose value this API quotes anyway, beside one it \
                   withholds: the app client id counts as a member that states its value",
            operation: "SignUp",
            body: json!({
                "ClientId": MALFORMED_CLIENT_ID,
                "Username": MALFORMED_USERNAME,
            }),
            expected: validation_errors(&[
                stated(
                    MALFORMED_CLIENT_ID,
                    "clientId",
                    &must_match(CLIENT_ID_EXPRESSION),
                ),
                withheld("username", &must_match(NAME_EXPRESSION)),
            ]),
        },
    ])
    .await;
}

#[tokio::test]
async fn the_members_of_one_refusal_otherwise_keep_the_order_their_shape_declares_them_in() {
    refused(vec![
        Row {
            case: "two members that both state their value: the declared order stands, the \
                   group name ahead of the pool id as `GetGroupRequest` declares them",
            operation: "GetGroup",
            body: json!({ "GroupName": "", "UserPoolId": MALFORMED_POOL_ID }),
            expected: validation_errors(&[
                stated("", "groupName", &at_least(1)),
                stated("", "groupName", &must_match(NAME_EXPRESSION)),
                stated(
                    MALFORMED_POOL_ID,
                    "userPoolId",
                    &must_match(POOL_ID_EXPRESSION),
                ),
            ]),
        },
        Row {
            case: "two members that both withhold it: the declared order stands there too",
            operation: "SignUp",
            body: json!({
                "ClientId": "1h57kf5cpq17m0eml12EXAMPLE",
                "SecretHash": MALFORMED_SECRET_HASH,
                "Username": MALFORMED_USERNAME,
            }),
            expected: validation_errors(&[
                withheld("secretHash", &must_match(SECRET_HASH_EXPRESSION)),
                withheld("username", &must_match(NAME_EXPRESSION)),
            ]),
        },
        Row {
            case: "one broken rule on a member that withholds its value: nothing to order",
            operation: "UpdateDeviceStatus",
            body: json!({
                "AccessToken": MALFORMED_ACCESS_TOKEN,
                "DeviceKey": "phone_5c0ffee1",
            }),
            expected: one_validation_error(&withheld(
                "accessToken",
                &must_match(ACCESS_TOKEN_EXPRESSION),
            )),
        },
        Row {
            case: "one broken rule on a member that states it: nothing to order either",
            operation: "UpdateDeviceStatus",
            body: json!({
                "AccessToken": WELL_FORMED_ACCESS_TOKEN,
                "DeviceKey": MALFORMED_DEVICE_KEY,
            }),
            expected: one_validation_error(&stated(
                MALFORMED_DEVICE_KEY,
                "deviceKey",
                &must_match(DEVICE_KEY_EXPRESSION),
            )),
        },
    ])
    .await;
}

#[tokio::test]
async fn a_request_inside_every_rule_is_served_and_read_back() {
    let router = router();
    let case = "a pool holding one group";
    let user_pool_id = pool(&router, case, None).await;

    // The refusals above answer broken rules and not every request: the same members, with
    // values inside both their expression and their bounds, are stored and reported back.
    let group_name = "clause-order-group";
    ok(
        &router,
        "CreateGroup",
        &json!({ "UserPoolId": &user_pool_id, "GroupName": group_name }),
    )
    .await;
    let read = ok(
        &router,
        "GetGroup",
        &json!({ "GroupName": group_name, "UserPoolId": &user_pool_id }),
    )
    .await;
    assert_eq!(
        read["Group"]["GroupName"],
        json!(group_name),
        "case {case:?}: expected the stored group {group_name:?}, got {read}"
    );
    assert_eq!(
        read["Group"]["UserPoolId"],
        json!(&user_pool_id),
        "case {case:?}: expected the group of the pool it was created in, got {read}"
    );
}
