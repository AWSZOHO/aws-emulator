// SPDX-License-Identifier: CC0-1.0

//! What `ListUserPoolReplicas` does with a `NextToken`, over the wire, driven exactly as an
//! SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.ListUserPoolReplicas`).
//!
//! The rule under test: **this listing serves every replica of a pool in ONE page — a pool
//! holds at most one replica per Region, far under the page this API serves at most — so it
//! mints no `NextToken` of its own, and a `NextToken` presented to it names no page of it and
//! resumes nothing: the request is answered with that single page rather than refused.** What
//! is still refused is the member's own modelled form: `PaginationKeyType` declares `@length`
//! min 1 and `@pattern` `^[\S]+$`
//! (`smithy_query(query="operation",operation="ListUserPoolReplicas")`), so a token outside
//! either is a request this endpoint reads as malformed and reports in its constraint envelope
//! — the `@length` floor first and the expression second, the order this endpoint states a
//! member's requirements in (`refusal_clause_order_by_member.rs`).
//!
//! The rows span what the rule generalises over: the FORM of the token (one character, a word,
//! a base64 blob of the shape an opaque page token takes, one past the longest a caller is
//! likely to send, and a page token this service minted for ANOTHER of its listings), and the
//! two ways a token leaves the member's modelled form (the empty string, which breaks both the
//! floor and the expression, and a value carrying whitespace, which breaks the expression
//! alone).
//!
//! The harness is the one `user_pool_replicas.rs` builds for this service, reached through
//! the test crate root rather than copied.

use serde_json::{json, Value};

use cognito_idp::state::{REPLICA_ROLE_PRIMARY, REPLICA_STATUS_ACTIVE};
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use super::user_pool_replicas::{
    call, error_code, error_message, expected_entry, ok, pool_in_tier, router, PRIMARY_REGION,
};

/// The error code a request this endpoint reads as malformed is refused with.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The expression `PaginationKeyType` declares, as a clause of this service quotes one: the
/// modelled text without the whole-value anchors.
const NO_WHITESPACE_EXPRESSION: &str = r"[\S]+";

/// The clause a refused `nextToken` earns: the value the request carried, the member, the
/// requirement.
fn clause(value: &str, requirement: &str) -> String {
    format!("Value '{value}' at 'nextToken' failed to satisfy constraint: {requirement}")
}

/// The requirement half of a `@pattern` clause.
fn must_match() -> String {
    format!("Member must satisfy regular expression pattern: {NO_WHITESPACE_EXPRESSION}")
}

/// The requirement half of a length MINIMUM clause.
fn at_least(bound: usize) -> String {
    format!("Member must have length greater than or equal to {bound}")
}

/// The replicas this listing reports for `user_pool_id` when `next_token` is presented to it,
/// with the `NextToken` the answer carries.
async fn listed_with_token(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    user_pool_id: &str,
    next_token: &str,
) -> (Vec<Value>, Value) {
    let listed = ok(
        router,
        "ListUserPoolReplicas",
        &json!({ "UserPoolId": user_pool_id, "NextToken": next_token }),
    )
    .await;
    let replicas = listed["UserPoolReplicas"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the listing answers a list, got {listed}"))
        .clone();
    let next = listed.get("NextToken").cloned().unwrap_or(Value::Null);
    (replicas, next)
}

/// A page token this service minted for ANOTHER of its listings: the `NextToken` the listing
/// of user pools hands back when it is asked for one pool at a time and the account holds
/// more than one.
async fn a_token_minted_for_another_listing(
    router: &smithy_server_runtime::MultiServiceRouter,
) -> String {
    let listed = ok(
        router,
        "ListUserPools",
        &json!({ "MaxResults": 1 }),
    )
    .await;
    listed["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("the listing of pools pages, got {listed}"))
        .to_string()
}

#[tokio::test]
async fn a_token_this_listing_never_minted_is_answered_with_the_pool_s_own_single_page() {
    let router = router();
    let (user_pool_id, pool_arn) = pool_in_tier(&router, "page-token-pool", None).await;
    // A second pool, so the listing of pools has a page token to hand out below.
    let (_, _) = pool_in_tier(&router, "page-token-other-pool", None).await;

    // The one page this listing has to serve: the pool's own Region, which holds the PRIMARY
    // replica.
    let only_page = vec![expected_entry(
        &pool_arn,
        PRIMARY_REGION,
        REPLICA_STATUS_ACTIVE,
        REPLICA_ROLE_PRIMARY,
    )];

    let minted_elsewhere = a_token_minted_for_another_listing(&router).await;
    let tokens: Vec<(&str, String)> = vec![
        ("a single character, the shortest the member admits", "a".to_string()),
        ("a word", "next-page".to_string()),
        (
            "a base64 blob, the shape an opaque page token takes",
            "eyJsYXN0S2V5IjoidXMtZWFzdC0xIn0=".to_string(),
        ),
        ("a token of a thousand characters", "t".repeat(1000)),
        (
            "a page token this service minted for its listing of user pools",
            minted_elsewhere,
        ),
    ];

    for (case, token) in &tokens {
        let (replicas, next) = listed_with_token(&router, case, &user_pool_id, token).await;
        assert_eq!(
            replicas, only_page,
            "case {case:?}: expected the pool's own single page {only_page:?}, got {replicas:?}"
        );
        assert_eq!(
            next,
            Value::Null,
            "case {case:?}: a listing that served every replica reports no NextToken, got {next}"
        );
    }
}

#[tokio::test]
async fn a_token_outside_the_member_s_modelled_form_is_refused_in_the_constraint_envelope() {
    let router = router();
    let (user_pool_id, _) = pool_in_tier(&router, "page-token-refusal-pool", None).await;

    // (case, the token submitted, the whole message the refusal states)
    let rows: Vec<(&str, &str, String)> = vec![
        (
            "the empty string, which breaks the floor and the expression at once",
            "",
            format!(
                "2 validation errors detected: {}; {}",
                clause("", &at_least(1)),
                clause("", &must_match())
            ),
        ),
        (
            "a token carrying a space, which breaks the expression alone",
            "next page",
            format!("1 validation error detected: {}", clause("next page", &must_match())),
        ),
        (
            "a token that is nothing but whitespace",
            "\t",
            format!("1 validation error detected: {}", clause("\t", &must_match())),
        ),
    ];

    for (case, token, expected) in rows {
        let (status, payload) = call(
            &router,
            "ListUserPoolReplicas",
            &json!({ "UserPoolId": &user_pool_id, "NextToken": token }),
        )
        .await;
        assert_eq!(
            (status, error_code(&payload)),
            (400, INVALID_PARAMETER),
            "case {case:?}: expected a 400 {INVALID_PARAMETER}, got {status} with {payload}"
        );
        let message = error_message(&payload);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}
