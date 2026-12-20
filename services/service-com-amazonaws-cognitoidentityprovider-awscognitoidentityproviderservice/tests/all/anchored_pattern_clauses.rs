// SPDX-License-Identifier: CC0-1.0

//! WHICH expression a constraint refusal of this service QUOTES, over the wire, driven
//! exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test, about no one operation: a `@pattern` clause quotes the expression
//! Amazon Cognito publishes for the violated member's TARGET SHAPE, and for the shapes it
//! publishes anchored that is the modelled text character for character — the whole-value
//! `^`/`$` pair included — on every operation carrying a member of that shape, while the
//! shapes it publishes without them keep the unanchored rendering. An anchored expression
//! describes the WHOLE value, so a clause quoting it without its anchors would advertise
//! that a value merely CONTAINING a conforming run is admissible, which such a member does
//! not admit.
//!
//! The rows differ along what the rule generalises over: which shape the member targets
//! (three), which operation carries it (seven), whether the member is a scalar or the
//! ELEMENT of a list (whose clause is stated at the collection with its whole declared set),
//! and which constraint the value broke (the expression, a length minimum, a length
//! maximum). The recorded cases — an uppercase 28-character `SessionId`, a
//! `CIMDPolicyId` of `ABCDEF0123456789`, and `URLPatterns` carrying `https://*` — are three
//! rows of it. The last rows are the rule's other side: a member whose shape this API
//! publishes WITHOUT anchors, on the same operations, still has them dropped.
//!
//! Every expression quoted here is the one the model declares for the shape named with it,
//! read with the `smithy_query` call in its comment.
//!
//! Beside it, the ORDER one member's two clauses are stated in where a value broke both its
//! `@length` bound and its expression: the administrative revocation of a session is recorded
//! stating the bound first, where a pair not recorded that way states the expression first —
//! the operation and the member together deciding it, which is the keying
//! `src/service/clause_order.rs` holds and tests over every pair.
//!
//! The harness is the one `log_delivery_configuration.rs` builds for this service, reached
//! through the test crate root rather than copied.

use serde_json::{json, Value};

use crate::log_delivery_configuration::{call, error_code, error_message, router};

/// The error every constraint refusal of this service carries.
const INVALID_PARAMETER_EXCEPTION: &str = "InvalidParameterException";

/// A `UserPoolId` inside `UserPoolIdType`'s `@length` 1..55 and its `^[\w-]+_[0-9a-zA-Z]+$`:
/// no row's request reaches a handler, so no pool has to exist.
const POOL_ID: &str = "us-east-1_anchoredclauses";

/// A `ClientId` inside `ClientIdType`'s `@length` 1..128 and its `^[\w+]+$`, for the rows
/// whose operation names an app client.
const CLIENT_ID: &str = "1h57kf5cpq17m0eml12EXAMPLE";

/// An `AccessToken` inside `TokenModelType`'s `^[A-Za-z0-9-_=.]+$`, for the self-service
/// revocation, which requires one. The value is never read: the request is refused for the
/// session it names before any handler runs.
const ACCESS_TOKEN: &str = "eyJraWQiOiJrZXkiLCJhbGciOiJSUzI1NiJ9.e30.c2ln";

/// The expression `SessionIdType` declares, which `SessionId` targets on both revocations
/// (`smithy_query(query="shape",shape="SessionIdType")`); `@length` 28..28 beside it.
const SESSION_ID_PATTERN: &str = r"^(tkn|sso)[a-z0-9]{25}$";

/// The expression `CIMDPolicyIdType` declares, which `CIMDPolicyId` targets wherever an
/// operation addresses a client-metadata policy
/// (`smithy_query(query="shape",shape="CIMDPolicyIdType")`); `@length` 1..64 beside it.
const CIMD_POLICY_ID_PATTERN: &str = r"^[a-z0-9]+$";

/// The expression `URLPatternType` declares, the ELEMENT shape of the `URLPatterns` list
/// (`smithy_query(query="shape",shape="URLPatternType")`); `@length` 12..256 beside it.
const URL_PATTERN_PATTERN: &str = r"^https://[!$-;=@-\[\]_a-z~]+$";

/// The expression `UserPoolIdType` declares, as a clause quotes it for a member whose shape
/// this API publishes WITHOUT the whole-value pair
/// (`smithy_query(query="shape",shape="UserPoolIdType")`).
const POOL_ID_PATTERN_QUOTED: &str = r"[\w-]+_[0-9a-zA-Z]+";

/// A session id of exactly the 28 characters `SessionIdType` bounds one to: `prefix`
/// followed by the 25 characters its expression admits after one. Built rather than
/// transcribed, so no row can sit outside the `@length` by a character.
fn session_id(prefix: &str) -> String {
    format!("{prefix}{}", "a".repeat(28 - prefix.len()))
}

/// A `CIMDPolicyId` inside `@length` 1..64 and outside the expression, which admits no
/// uppercase letter.
const UPPERCASE_POLICY_ID: &str = "ABCDEF0123456789";

/// A `UserPoolId` inside `@length` 1..55 and outside `UserPoolIdType`'s expression, which
/// requires the region prefix and the underscore.
const MALFORMED_POOL_ID: &str = "not-a-pool-id";

/// The envelope the framework states one broken constraint in.
fn one_validation_error(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The clause a refusal states at `member` for the `quoted` value it carried there.
fn clause(quoted: &str, member: &str, requirement: &str) -> String {
    format!("Value '{quoted}' at '{member}' failed to satisfy constraint: {requirement}")
}

/// The requirement half of a `@pattern`, of a length MAXIMUM and of a length MINIMUM.
fn must_match(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}
fn at_most(bound: usize) -> String {
    format!("Member must have length less than or equal to {bound}")
}
fn at_least(bound: usize) -> String {
    format!("Member must have length greater than or equal to {bound}")
}

/// The whole set `URLPatternType` declares, as a clause nests it at the list member carrying
/// it: the `@length` maximum, its minimum, then the expression.
fn url_pattern_set() -> String {
    format!(
        "Member must satisfy constraint: [{}, {}, {}]",
        at_most(256),
        at_least(12),
        must_match(URL_PATTERN_PATTERN)
    )
}

/// A list as a clause quotes it: the elements in position order, comma separated, in
/// brackets.
fn rendered_list(elements: &[&str]) -> String {
    format!("[{}]", elements.join(", "))
}

/// A `CreateCIMDPolicy` request whose `URLPatterns` carries `patterns`.
fn create_policy(patterns: &[&str]) -> Value {
    json!({
        "UserPoolId": POOL_ID,
        "ClientId": CLIENT_ID,
        "PolicyName": "anchored-clause-policy",
        "URLPatterns": patterns,
    })
}

/// One row: the request a member's own constraint refuses, and the clause the refusal
/// states — with the expression quoted as this API publishes it for that member's shape.
struct Row {
    case: &'static str,
    operation: &'static str,
    body: Value,
    member: &'static str,
    quoted: String,
    requirement: String,
}

/// The rows, built here because each carries an owned JSON body.
fn rows() -> Vec<Row> {
    // An element one character past `URLPatternType`'s maximum, and one carrying a character
    // the expression's class leaves out (`?`), both inside the list's own `@length` 1..5.
    let past_the_element_maximum = format!("https://{}", "a".repeat(249));
    vec![
        // The three shapes this API publishes ANCHORED, each on an operation that carries a
        // member of it.
        Row {
            case: "an uppercase session id on the administrative revocation",
            operation: "AdminRevokeUserSession",
            body: json!({
                "UserPoolId": POOL_ID,
                "Username": "anchored-clause-user",
                "SessionId": session_id("TKN"),
            }),
            member: "sessionId",
            quoted: session_id("TKN"),
            requirement: must_match(SESSION_ID_PATTERN),
        },
        Row {
            case: "the same session id on the self-service revocation",
            operation: "RevokeUserSession",
            body: json!({
                "AccessToken": ACCESS_TOKEN,
                "SessionId": session_id("TKN"),
            }),
            member: "sessionId",
            quoted: session_id("TKN"),
            requirement: must_match(SESSION_ID_PATTERN),
        },
        Row {
            case: "an uppercase policy id on the read of a policy",
            operation: "DescribeCIMDPolicy",
            body: json!({ "UserPoolId": POOL_ID, "CIMDPolicyId": UPPERCASE_POLICY_ID }),
            member: "cIMDPolicyId",
            quoted: UPPERCASE_POLICY_ID.to_string(),
            requirement: must_match(CIMD_POLICY_ID_PATTERN),
        },
        Row {
            case: "the same policy id on the delete of a policy",
            operation: "DeleteCIMDPolicy",
            body: json!({ "UserPoolId": POOL_ID, "CIMDPolicyId": UPPERCASE_POLICY_ID }),
            member: "cIMDPolicyId",
            quoted: UPPERCASE_POLICY_ID.to_string(),
            requirement: must_match(CIMD_POLICY_ID_PATTERN),
        },
        Row {
            case: "the same policy id on the listing of a policy's URLs",
            operation: "ListClientMetadataURLs",
            body: json!({ "UserPoolId": POOL_ID, "CIMDPolicyId": UPPERCASE_POLICY_ID }),
            member: "cIMDPolicyId",
            quoted: UPPERCASE_POLICY_ID.to_string(),
            requirement: must_match(CIMD_POLICY_ID_PATTERN),
        },
        Row {
            case: "the same policy id on the cache action over one of its URLs",
            operation: "UpdateClientMetadataURLState",
            body: json!({
                "UserPoolId": POOL_ID,
                "CIMDPolicyId": UPPERCASE_POLICY_ID,
                "URL": "https://example.com",
                "Action": "INVALIDATE",
            }),
            member: "cIMDPolicyId",
            quoted: UPPERCASE_POLICY_ID.to_string(),
            requirement: must_match(CIMD_POLICY_ID_PATTERN),
        },
        // The ELEMENT of a list, whose clause is stated at the collection with the element
        // shape's whole set — the expression inside it quoted the same way.
        Row {
            case: "a URL pattern under the element minimum, on the policy create",
            operation: "CreateCIMDPolicy",
            body: create_policy(&["https://*"]),
            member: "uRLPatterns",
            quoted: rendered_list(&["https://*"]),
            requirement: url_pattern_set(),
        },
        Row {
            case: "a URL pattern outside the element expression, on the policy create",
            operation: "CreateCIMDPolicy",
            body: create_policy(&["https://example.com/?q=1"]),
            member: "uRLPatterns",
            quoted: rendered_list(&["https://example.com/?q=1"]),
            requirement: url_pattern_set(),
        },
        Row {
            case: "a URL pattern one character past the element maximum, on the update",
            operation: "UpdateCIMDPolicy",
            body: json!({
                "UserPoolId": POOL_ID,
                "CIMDPolicyId": "policy0123456789",
                "ClientId": CLIENT_ID,
                "URLPatterns": [&past_the_element_maximum],
            }),
            member: "uRLPatterns",
            quoted: rendered_list(&[&past_the_element_maximum]),
            requirement: url_pattern_set(),
        },
        // The other side of the rule: a member whose shape this API publishes WITHOUT the
        // whole-value pair keeps it dropped, on the very operations above.
        Row {
            case: "a malformed pool id on the administrative revocation",
            operation: "AdminRevokeUserSession",
            body: json!({
                "UserPoolId": MALFORMED_POOL_ID,
                "Username": "anchored-clause-user",
                "SessionId": session_id("tkn"),
            }),
            member: "userPoolId",
            quoted: MALFORMED_POOL_ID.to_string(),
            requirement: must_match(POOL_ID_PATTERN_QUOTED),
        },
        Row {
            case: "a malformed pool id on the read of a policy",
            operation: "DescribeCIMDPolicy",
            body: json!({
                "UserPoolId": MALFORMED_POOL_ID,
                "CIMDPolicyId": "policy0123456789",
            }),
            member: "userPoolId",
            quoted: MALFORMED_POOL_ID.to_string(),
            requirement: must_match(POOL_ID_PATTERN_QUOTED),
        },
    ]
}

#[tokio::test]
async fn a_pattern_clause_quotes_the_expression_published_for_the_members_shape() {
    let router = router();

    for row in rows() {
        let case = row.case;
        let (status, payload) = call(&router, row.operation, &row.body).await;
        assert_eq!(
            (status, error_code(&payload)),
            (400, INVALID_PARAMETER_EXCEPTION),
            "case {case:?}: a value outside its shape's rules is refused, got {status} with \
             {payload}"
        );
        let message = error_message(&payload);
        let expected = one_validation_error(&clause(&row.quoted, row.member, &row.requirement));
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn a_session_id_past_its_length_is_reported_for_that_bound_before_its_form() {
    let router = router();

    // One value can break two of a member's requirements at once, and the administrative
    // revocation is recorded stating the `@length` bound a session id broke ahead of the
    // expression it also broke — both clauses about the one member, in one counted envelope.
    let past_the_bound = format!("{}z", session_id("tkn"));
    let body = json!({
        "UserPoolId": POOL_ID,
        "Username": "anchored-clause-user",
        "SessionId": &past_the_bound,
    });
    let (status, payload) = call(&router, "AdminRevokeUserSession", &body).await;
    assert_eq!(
        (status, error_code(&payload)),
        (400, INVALID_PARAMETER_EXCEPTION),
        "a session id past its length is refused, got {status} with {payload}"
    );
    let expected = format!(
        "2 validation errors detected: {}; {}",
        clause(&past_the_bound, "sessionId", &at_most(28)),
        clause(
            &past_the_bound,
            "sessionId",
            &must_match(SESSION_ID_PATTERN)
        )
    );
    let message = error_message(&payload);
    assert_eq!(
        message, expected,
        "expected the bound ahead of the expression: {expected:?}, got {message:?}"
    );
}

#[tokio::test]
async fn an_anchored_expression_is_quoted_whole_rather_than_as_a_substring_match() {
    let router = router();

    // The consequence a client reads off the clause: the expression it quotes, read as
    // written, admits the value it was quoted for only when the value matches it WHOLE. A
    // value that merely CONTAINS a conforming run — the recorded id with text around it — is
    // refused, and the clause quoting an unanchored expression would have said otherwise.
    let rows: [(&str, &str, Value, &str, &str); 2] = [
        (
            "a conforming session id with text around it",
            "AdminRevokeUserSession",
            json!({
                "UserPoolId": POOL_ID,
                "Username": "anchored-clause-user",
                "SessionId": session_id("xtkn"),
            }),
            "sessionId",
            SESSION_ID_PATTERN,
        ),
        (
            "a conforming policy id with text around it",
            "DescribeCIMDPolicy",
            json!({ "UserPoolId": POOL_ID, "CIMDPolicyId": "policy0123456789-SUFFIX" }),
            "cIMDPolicyId",
            CIMD_POLICY_ID_PATTERN,
        ),
    ];
    for (case, operation, body, member, pattern) in rows {
        let (status, payload) = call(&router, operation, &body).await;
        assert_eq!(
            (status, error_code(&payload)),
            (400, INVALID_PARAMETER_EXCEPTION),
            "case {case:?}: a value that only contains a conforming run is refused, got \
             {status} with {payload}"
        );
        let message = error_message(&payload);
        assert!(
            message.contains(&format!("at '{member}'")) && message.contains(&must_match(pattern)),
            "case {case:?}: the clause names {member:?} and quotes {pattern:?}, got {message:?}"
        );
    }
}
