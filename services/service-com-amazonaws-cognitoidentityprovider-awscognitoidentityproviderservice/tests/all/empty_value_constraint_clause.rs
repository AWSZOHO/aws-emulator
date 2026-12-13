// SPDX-License-Identifier: CC0-1.0

//! What a constraint refusal of this service states about the VALUE the request submitted,
//! over the wire, driven exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: **a clause quotes the value the request carried at the refused
//! member — including the empty string, which is quoted as the nothing it is (`Value '' at
//! '<member>' …`) — except where the model marks that member `@sensitive`, in which case
//! the clause reads `Value at '<member>' failed to satisfy constraint: <requirement>` with
//! no value between the two halves whatever that value was
//! (`sensitive_member_refusal_values.rs` is that mark's own suite). The `@length` FLOOR an
//! EMPTY value falls short of is stated BEFORE the `@pattern` expression it does not match,
//! except on the operation/member pairs whose own refusals are recorded the other way round
//! (`refusal_clause_order_by_operation.rs` owns that table).** Everything else is
//! unchanged: the envelope, the member path and the requirement are the ones every other
//! clause carries, every requirement other than that floor is still stated behind the
//! expression (`clause_order_states_the_expression_first.rs`), and an ABSENT member keeps the
//! `Value null at …` an absence is stated with.
//!
//! The rows span what the rule generalises over: the member and the shape it targets
//! (`Username` -> `UsernameType`, `UserPoolId` -> `UserPoolIdType`, `ClientId` ->
//! `ClientIdType`, `GroupName` -> `GroupNameType`, `SecretHash` -> `SecretHashType`,
//! `Password` -> `PasswordType`, `TermsName` -> `TermsNameType`, an attribute's `Name` ->
//! `AttributeNameType`, from `smithy_query(query="shape",shape="UsernameType,UserPoolIdType,\
//! ClientIdType,GroupNameType,SecretHashType,PasswordType,TermsNameType,AttributeNameType")`),
//! how many requirements the value breaks (a floor AND an expression, an expression
//! alone where the model declares no floor above zero, a ceiling), whether the model marks
//! the member `@sensitive`, where the member sits (a top-level member and a member inside a
//! list element), and the operation carrying it.
//!
//! The second table widens the same rule over the OPERATIONS that refuse an empty member and
//! over more of the shapes they carry it in (a schema attribute's `Name` ->
//! `CustomAttributeNameType`, `JobId` -> `UserImportJobIdType`, `PaginationToken` ->
//! `SearchPaginationTokenType` and `PaginationKeyType`, `PoolName` -> `UserPoolNameType`,
//! `Code` -> `ConfirmationCodeType`, a scope's `ScopeDescription` ->
//! `ResourceServerScopeDescriptionType`, from
//! `smithy_query(query="shape",shape="CustomAttributeNameType,UserImportJobIdType,\
//! SearchPaginationTokenType,PaginationKeyType,UserPoolNameType,ConfirmationCodeType,\
//! ResourceServerScopeDescriptionType")`): a member whose shape declares a floor and NO
//! expression at all, a member nested in the first and in the second element of a submitted
//! list, a request addressed by an access token rather than by a pool id, and the one
//! operation/member pair recorded stating the expression ahead of the floor.
//!
//! The harness is the one `log_delivery_configuration.rs` builds for this service, reached
//! through the test crate root rather than copied.

use serde_json::{json, Value};

use super::log_delivery_configuration::{call, error_code, error_message, ok, pool, router};

/// The error code every refusal of a bad parameter of this service carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// A `UserPoolId` inside `UserPoolIdType`'s `@length` 1..55 and its
/// `^[\w-]+_[0-9a-zA-Z]+$`, carried by every row whose refused member is not the pool id.
const WELL_FORMED_POOL_ID: &str = "us-east-1_examplepool";

/// A `ClientId` inside `ClientIdType`'s `@length` 1..128 and its `^[\w+]+$`.
const WELL_FORMED_CLIENT_ID: &str = "1h57kf5cpq17m0eml12EXAMPLE";

/// A `Username` inside `UsernameType`'s rules.
const WELL_FORMED_USERNAME: &str = "jane.doe";

/// An `AccessToken` inside `TokenModelType`'s `^[A-Za-z0-9-_=.]+$`, carried by the rows whose
/// operation is addressed by the caller's own token rather than by a pool id.
const WELL_FORMED_ACCESS_TOKEN: &str = "header.payload.signature";

/// A `ScopeName` inside `ResourceServerScopeNameType`'s `@length` 1..256 and its
/// `^[\x21\x23-\x2E\x30-\x5B\x5D-\x7E]+$`, carried beside each refused scope description.
const WELL_FORMED_SCOPE_NAME: &str = "exampleScope";

/// A `ResourceServerIdentifierType` and a `ResourceServerNameType` inside their own rules, so
/// the only member a resource-server row refuses is the scope's description.
const WELL_FORMED_RESOURCE_SERVER_IDENTIFIER: &str = "exampleResourceServer";
const WELL_FORMED_RESOURCE_SERVER_NAME: &str = "example resource server";

/// One custom scope of a resource server: a well-formed name and the description under test.
fn scope(description: &str) -> Value {
    json!({ "ScopeName": WELL_FORMED_SCOPE_NAME, "ScopeDescription": description })
}

/// A password a default pool's policy accepts, for the row that is served.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// The envelope the framework states one broken constraint in.
fn one_validation_error(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The envelope the framework states SEVERAL broken constraints in: the count it announces,
/// and the clauses joined the way it joins them, in the order this endpoint states them.
fn validation_errors(clauses: &[String]) -> String {
    format!(
        "{} validation errors detected: {}",
        clauses.len(),
        clauses.join("; ")
    )
}

/// The clause a member the model marks `@sensitive` earns: the member and the requirement,
/// and no value at all, whatever value the request carried.
fn valueless(path: &str, requirement: &str) -> String {
    format!("Value at '{path}' failed to satisfy constraint: {requirement}")
}

/// The clause every other member earns: the value the request carried, the member, the
/// requirement.
fn quoted(value: &str, path: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{path}' failed to satisfy constraint: {requirement}")
}

/// The requirement half of a `@pattern` clause: the expression as this service quotes one.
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

/// One row: a request carrying an empty value, and the whole message its refusal states.
struct Row {
    case: &'static str,
    operation: &'static str,
    body: Value,
    expected: String,
}

#[tokio::test]
async fn an_empty_value_is_quoted_as_nothing_and_its_floor_stated_first() {
    let router = router();

    // The expressions, as this service quotes one: the modelled text without the
    // whole-value anchors, except for a terms document's own members, which are quoted as
    // the model writes them, and a member carrying a password or naming a user attribute,
    // for which this API publishes an expression of its own.
    let username_expression = r"[\p{L}\p{M}\p{S}\p{N}\p{P}]+";
    let pool_id_expression = r"[\w-]+_[0-9a-zA-Z]+";
    let client_id_expression = r"[\w+]+";
    let secret_hash_expression = r"[\w+=/]+";
    let password_expression = r"^[\S]+.*[\S]+$";
    let terms_name_expression = "^(terms-of-use|privacy-policy)$";
    let attribute_name_expression = r"[\p{L}\p{M}\p{S}\p{N}\p{P}]+";

    let rows = vec![
        Row {
            case: "an empty username on a sign-up",
            operation: "SignUp",
            body: json!({ "ClientId": WELL_FORMED_CLIENT_ID, "Username": "" }),
            expected: validation_errors(&[
                valueless("username", &at_least(1)),
                valueless("username", &must_match(username_expression)),
            ]),
        },
        Row {
            case: "an empty pool id on a listing",
            operation: "ListUserPoolClients",
            body: json!({ "UserPoolId": "" }),
            expected: validation_errors(&[
                quoted("", "userPoolId", &at_least(1)),
                quoted("", "userPoolId", &must_match(pool_id_expression)),
            ]),
        },
        Row {
            case: "an empty client id beside a well-formed pool id",
            operation: "DescribeUserPoolClient",
            body: json!({ "UserPoolId": WELL_FORMED_POOL_ID, "ClientId": "" }),
            expected: validation_errors(&[
                quoted("", "clientId", &at_least(1)),
                quoted("", "clientId", &must_match(client_id_expression)),
            ]),
        },
        Row {
            case: "an empty group name on a read of one group",
            operation: "GetGroup",
            body: json!({ "UserPoolId": WELL_FORMED_POOL_ID, "GroupName": "" }),
            expected: validation_errors(&[
                quoted("", "groupName", &at_least(1)),
                quoted("", "groupName", &must_match(username_expression)),
            ]),
        },
        Row {
            case: "an empty secret hash beside well-formed required members, whose member the \
                   model marks",
            operation: "SignUp",
            body: json!({
                "ClientId": WELL_FORMED_CLIENT_ID,
                "Username": WELL_FORMED_USERNAME,
                "SecretHash": "",
            }),
            expected: validation_errors(&[
                valueless("secretHash", &at_least(1)),
                valueless("secretHash", &must_match(secret_hash_expression)),
            ]),
        },
        Row {
            case: "an empty password, whose declared floor is zero, so only its expression \
                   is broken, and whose member the model marks",
            operation: "SignUp",
            body: json!({
                "ClientId": WELL_FORMED_CLIENT_ID,
                "Username": WELL_FORMED_USERNAME,
                "Password": "",
            }),
            expected: one_validation_error(&valueless(
                "password",
                &must_match(password_expression),
            )),
        },
        Row {
            case: "an empty terms name, a member the model declares no length for at all",
            operation: "DescribeTermsByClient",
            body: json!({
                "UserPoolId": WELL_FORMED_POOL_ID,
                "ClientId": WELL_FORMED_CLIENT_ID,
                "TermsName": "",
            }),
            expected: one_validation_error(&quoted(
                "",
                "termsName",
                &must_match(terms_name_expression),
            )),
        },
        Row {
            case: "an empty attribute name inside a list element",
            operation: "SignUp",
            body: json!({
                "ClientId": WELL_FORMED_CLIENT_ID,
                "Username": WELL_FORMED_USERNAME,
                "UserAttributes": [{ "Name": "", "Value": "jane@example.test" }],
            }),
            expected: validation_errors(&[
                quoted("", "userAttributes.1.member.name", &at_least(1)),
                quoted(
                    "",
                    "userAttributes.1.member.name",
                    &must_match(attribute_name_expression),
                ),
            ]),
        },
    ];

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
async fn a_quoted_value_keeps_its_half_and_the_order_it_is_stated_in() {
    let router = router();

    // The boundary of the rule: what it does NOT change. A value is quoted however short it
    // is, including one under its member's floor; a member the model marks states no value
    // whatever text or nothing its own carried, which is the mark's rule and not this one
    // (`sensitive_member_refusal_values.rs`); and a member breaking both its expression and
    // a CEILING states the expression first, the floor being the one requirement stated
    // ahead of it.
    let short_session = "abcde";
    let over_long_username = format!("jane doe {}", "u".repeat(120));
    let over_long_pool_id = format!("us east 1_{}", "p".repeat(50));
    let username_expression = r"[\p{L}\p{M}\p{S}\p{N}\p{P}]+";
    let pool_id_expression = r"[\w-]+_[0-9a-zA-Z]+";

    let rows = vec![
        Row {
            case: "a session of five characters, under SessionType's floor of 20, whose \
                   member the model marks",
            operation: "RespondToAuthChallenge",
            body: json!({
                "ClientId": WELL_FORMED_CLIENT_ID,
                "ChallengeName": "SMS_MFA",
                "Session": short_session,
            }),
            expected: one_validation_error(&valueless("session", &at_least(20))),
        },
        Row {
            case: "an over-long username carrying a space, breaking its expression and its \
                   ceiling",
            operation: "AdminGetUser",
            body: json!({
                "UserPoolId": WELL_FORMED_POOL_ID,
                "Username": over_long_username.clone(),
            }),
            expected: validation_errors(&[
                valueless("username", &must_match(username_expression)),
                valueless("username", &at_most(128)),
            ]),
        },
        Row {
            case: "an over-long pool id carrying spaces, a member the model marks nowhere, \
                   breaking its expression and its ceiling",
            operation: "DescribeUserPool",
            body: json!({ "UserPoolId": over_long_pool_id.clone() }),
            expected: validation_errors(&[
                quoted(
                    &over_long_pool_id,
                    "userPoolId",
                    &must_match(pool_id_expression),
                ),
                quoted(&over_long_pool_id, "userPoolId", &at_most(55)),
            ]),
        },
        Row {
            case: "a member the request left out, which has no value and is no empty one",
            operation: "DescribeUserPoolClient",
            body: json!({ "UserPoolId": WELL_FORMED_POOL_ID }),
            expected: one_validation_error(
                "Value null at 'clientId' failed to satisfy constraint: Member must not be null",
            ),
        },
    ];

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
async fn an_empty_value_is_quoted_on_every_operation_that_refuses_one() {
    let router = router();

    // The expressions, as this service quotes one: the text each member's target shape
    // declares, without the whole-value anchors
    // (`smithy_query(query="shape",shape="CustomAttributeNameType,GroupNameType,\
    // UserImportJobIdType,SearchPaginationTokenType,UserPoolNameType,ConfirmationCodeType,\
    // PaginationKeyType,ClientIdType")`). `ResourceServerScopeDescriptionType` declares a
    // `@length` and no expression at all, so its refusal carries the floor alone.
    let custom_attribute_name_expression = r"[\p{L}\p{M}\p{S}\p{N}\p{P}]+";
    let group_name_expression = r"[\p{L}\p{M}\p{S}\p{N}\p{P}]+";
    let import_job_id_expression = "import-[0-9a-zA-Z-]+";
    let no_whitespace_expression = r"[\S]+";
    let pool_name_expression = r"[\w\s+=,.@-]+";
    let client_id_expression = r"[\w+]+";

    let rows = vec![
        Row {
            case: "an empty schema attribute name inside the first submitted schema entry, on \
                   the create of a pool",
            operation: "CreateUserPool",
            body: json!({
                "PoolName": "empty-schema-name-pool",
                "Schema": [{ "Name": "", "AttributeDataType": "String" }],
            }),
            expected: validation_errors(&[
                quoted("", "schema.1.member.name", &at_least(1)),
                quoted(
                    "",
                    "schema.1.member.name",
                    &must_match(custom_attribute_name_expression),
                ),
            ]),
        },
        Row {
            case: "an empty group name on the delete of a group",
            operation: "DeleteGroup",
            body: json!({ "UserPoolId": WELL_FORMED_POOL_ID, "GroupName": "" }),
            expected: validation_errors(&[
                quoted("", "groupName", &at_least(1)),
                quoted("", "groupName", &must_match(group_name_expression)),
            ]),
        },
        Row {
            case: "an empty job id on the read of a user import job",
            operation: "DescribeUserImportJob",
            body: json!({ "UserPoolId": WELL_FORMED_POOL_ID, "JobId": "" }),
            expected: validation_errors(&[
                quoted("", "jobId", &at_least(1)),
                quoted("", "jobId", &must_match(import_job_id_expression)),
            ]),
        },
        Row {
            case: "an empty pagination token on the listing of the caller's own devices, \
                   addressed by an access token rather than by a pool id",
            operation: "ListDevices",
            body: json!({
                "AccessToken": WELL_FORMED_ACCESS_TOKEN,
                "Limit": 5,
                "PaginationToken": "",
            }),
            expected: validation_errors(&[
                quoted("", "paginationToken", &at_least(1)),
                quoted("", "paginationToken", &must_match(no_whitespace_expression)),
            ]),
        },
        Row {
            case: "an empty scope description inside the first submitted scope, on the create \
                   of a resource server, whose shape declares a floor and no expression",
            operation: "CreateResourceServer",
            body: json!({
                "UserPoolId": WELL_FORMED_POOL_ID,
                "Identifier": WELL_FORMED_RESOURCE_SERVER_IDENTIFIER,
                "Name": WELL_FORMED_RESOURCE_SERVER_NAME,
                "Scopes": [scope("")],
            }),
            expected: one_validation_error(&quoted(
                "",
                "scopes.1.member.scopeDescription",
                &at_least(1),
            )),
        },
        Row {
            case: "an empty scope description inside the SECOND submitted scope, beside a \
                   described one, on the update of a resource server",
            operation: "UpdateResourceServer",
            body: json!({
                "UserPoolId": WELL_FORMED_POOL_ID,
                "Identifier": WELL_FORMED_RESOURCE_SERVER_IDENTIFIER,
                "Name": WELL_FORMED_RESOURCE_SERVER_NAME,
                "Scopes": [scope("a described scope"), scope("")],
            }),
            expected: one_validation_error(&quoted(
                "",
                "scopes.2.member.scopeDescription",
                &at_least(1),
            )),
        },
        Row {
            case: "an empty pool name on the update of a pool",
            operation: "UpdateUserPool",
            body: json!({ "UserPoolId": WELL_FORMED_POOL_ID, "PoolName": "" }),
            expected: validation_errors(&[
                quoted("", "poolName", &at_least(1)),
                quoted("", "poolName", &must_match(pool_name_expression)),
            ]),
        },
        Row {
            case: "an empty confirmation code on the verification of an attribute",
            operation: "VerifyUserAttribute",
            body: json!({
                "AccessToken": WELL_FORMED_ACCESS_TOKEN,
                "AttributeName": "email",
                "Code": "",
            }),
            expected: validation_errors(&[
                quoted("", "code", &at_least(1)),
                quoted("", "code", &must_match(no_whitespace_expression)),
            ]),
        },
        Row {
            case: "an empty pagination token on the listing of a pool's user import jobs",
            operation: "ListUserImportJobs",
            body: json!({
                "UserPoolId": WELL_FORMED_POOL_ID,
                "MaxResults": 10,
                "PaginationToken": "",
            }),
            expected: validation_errors(&[
                quoted("", "paginationToken", &at_least(1)),
                quoted("", "paginationToken", &must_match(no_whitespace_expression)),
            ]),
        },
        Row {
            // The one row whose clauses are stated expression-first, that pair being one of
            // the recorded ones (`refusal_clause_order_by_operation.rs`): the value half is
            // this suite's rule either way, and it is quoted on a member the model MARKS,
            // the app client id being the marked member this endpoint states anyway.
            case: "an empty app client id on the add of a further client secret",
            operation: "AddUserPoolClientSecret",
            body: json!({ "UserPoolId": WELL_FORMED_POOL_ID, "ClientId": "" }),
            expected: validation_errors(&[
                quoted("", "clientId", &must_match(client_id_expression)),
                quoted("", "clientId", &at_least(1)),
            ]),
        },
    ];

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
async fn a_request_whose_values_all_have_text_is_served() {
    let router = router();
    let user_pool_id = pool(&router, "a pool the served sign-up registers into", None).await;
    let created = ok(
        &router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "empty-value-client",
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await;
    let client_id = created["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted client id: {created}"))
        .to_string();

    // The refusals above answer a broken rule and not every request: the same operation,
    // with a value for each member, registers the user and reports the subject it minted.
    let registered = ok(
        &router,
        "SignUp",
        &json!({
            "ClientId": client_id,
            "Username": WELL_FORMED_USERNAME,
            "Password": GOOD_PASSWORD,
        }),
    )
    .await;
    assert!(
        registered["UserSub"].as_str().is_some_and(|sub| !sub.is_empty()),
        "the sign-up reports the subject it minted, got {registered}"
    );
}
