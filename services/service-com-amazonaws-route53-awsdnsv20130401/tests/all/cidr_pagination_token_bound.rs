// SPDX-License-Identifier: CC0-1.0

//! RULE: the CIDR collection listings accept a pagination token of at most 256
//! characters, and a longer one is refused through the per-member validation envelope
//! naming `nextToken` and that length.
//!
//! `ListCidrBlocks`, `ListCidrCollections` and `ListCidrLocations` are the listings of
//! this API that page on an opaque `NextToken` bound to the `nexttoken` query parameter
//! (`smithy_query(query="operation",operation="ListCidrBlocks,ListCidrCollections,\
//! ListCidrLocations")`). The length they accept is narrower than the `@length 0..1024`
//! their model declares for the FIELD, and the two bounds are layered: a token inside the
//! field bound that those APIs do not accept is refused against the accepted length,
//! while a token past the field bound is refused against the field's own.
//!
//! The rows span what the rule generalises over: the three listings, the length of the
//! token (at the accepted length, one past it, far past it, at the field bound and past
//! it) and the listing a token is sent to — plus the control that bounds the rule, a
//! listing of ANOTHER resource, whose token is held to the field bound alone.
//!
//! The harness (`router`, `call`, `Reply`) comes from `hosted_zone_records`, so every
//! request goes through the same router a socket-served request goes through.

use super::hosted_zone_records::{call, router};

/// The one input error this service's model declares for an input it cannot use.
const INVALID_INPUT: &str = "InvalidInput";

/// The length of token the CIDR collection listings accept.
const ACCEPTED: usize = 256;

/// The `@length` maximum their model declares for the token FIELD.
const FIELD_BOUND: usize = 1024;

/// A UUID of the form `UUID`'s own pattern admits, for the two listings addressed at a
/// collection; no collection of the store carries it, which the refusal below comes
/// before.
const COLLECTION: &str = "8f4c7b3e-1a2b-4c3d-9e8f-0a1b2c3d4e5f";

/// A token of `length` ASCII letters.
fn token_of(length: usize) -> String {
    "A".repeat(length)
}

/// The clause a refused token earns: the per-member envelope naming the member, the
/// whole token and the length that was exceeded.
fn clause(token: &str, bound: usize) -> String {
    format!(
        "1 validation error detected: Value '{token}' at 'nextToken' failed to satisfy \
         constraint: Member must have length less than or equal to {bound}"
    )
}

/// The listings this suite drives, by the URI a `nexttoken` is sent to.
fn cidr_listings() -> [(&'static str, String); 3] {
    [
        ("ListCidrCollections", "/2013-04-01/cidrcollection".to_string()),
        (
            "ListCidrLocations",
            format!("/2013-04-01/cidrcollection/{COLLECTION}"),
        ),
        (
            "ListCidrBlocks",
            format!("/2013-04-01/cidrcollection/{COLLECTION}/cidrblocks"),
        ),
    ]
}

#[tokio::test]
async fn a_token_past_the_accepted_length_is_refused_naming_that_length() {
    let router = router();
    for (listing, path) in cidr_listings() {
        for length in [ACCEPTED + 1, ACCEPTED + 64, FIELD_BOUND] {
            let case = format!("{listing} with a token of {length} characters");
            let token = token_of(length);
            let reply = call(&router, "GET", &format!("{path}?nexttoken={token}"), "").await;
            assert_eq!(
                (reply.status, reply.error_code()),
                (400, INVALID_INPUT),
                "case {case:?}: expected 400 {INVALID_INPUT}, got {} with body {}",
                reply.status,
                reply.body
            );
            let message = reply.first("Error/Message").unwrap_or_default();
            assert_eq!(
                message,
                clause(&token, ACCEPTED),
                "case {case:?}: expected the clause naming the accepted length, got \
                 {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_token_past_the_field_bound_is_refused_against_that_bound() {
    // The layering: the field's own `@length` is what refuses a token past it, so one
    // parameter is never answered the narrower limit for a value the field itself does
    // not admit.
    let router = router();
    for (listing, path) in cidr_listings() {
        for length in [FIELD_BOUND + 1, FIELD_BOUND + 1024] {
            let case = format!("{listing} with a token of {length} characters");
            let token = token_of(length);
            let reply = call(&router, "GET", &format!("{path}?nexttoken={token}"), "").await;
            let message = reply.first("Error/Message").unwrap_or_default();
            assert_eq!(
                message,
                clause(&token, FIELD_BOUND),
                "case {case:?}: expected the clause naming the field bound, got {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_token_inside_the_accepted_length_is_served_by_the_listing() {
    // The other half of the rule: a token the listings accept is handed to the listing,
    // which then answers about the token or the collection rather than about its length.
    // The rows include the accepted length exactly.
    let router = router();
    for (listing, path) in cidr_listings() {
        for length in [1usize, ACCEPTED - 1, ACCEPTED] {
            let case = format!("{listing} with a token of {length} characters");
            let token = token_of(length);
            let reply = call(&router, "GET", &format!("{path}?nexttoken={token}"), "").await;
            let message = reply.first("Error/Message").unwrap_or_default();
            assert!(
                !message.contains("failed to satisfy constraint"),
                "case {case:?}: a token inside the accepted length must reach the listing, \
                 got {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_listing_of_another_resource_holds_its_token_to_the_field_bound() {
    // The control: the accepted length above is the CIDR collection APIs', so a listing
    // of another resource serves a token those APIs would refuse and holds it to the
    // `@length` its model declares.
    let router = router();
    let inside_the_field_bound = token_of(ACCEPTED + 1);
    let past_the_field_bound = token_of(FIELD_BOUND + 1);

    let served = call(
        &router,
        "GET",
        &format!("/2013-04-01/queryloggingconfig?nexttoken={inside_the_field_bound}"),
        "",
    )
    .await;
    let message = served.first("Error/Message").unwrap_or_default();
    assert!(
        !message.contains(&format!("less than or equal to {ACCEPTED}")),
        "case \"a query logging config listing\": the accepted length of the CIDR \
         listings must not bound another listing's token, got {message:?}"
    );

    let refused = call(
        &router,
        "GET",
        &format!("/2013-04-01/queryloggingconfig?nexttoken={past_the_field_bound}"),
        "",
    )
    .await;
    let message = refused.first("Error/Message").unwrap_or_default();
    assert_eq!(
        message,
        clause(&past_the_field_bound, FIELD_BOUND),
        "case \"a query logging config listing past the field bound\": expected the \
         clause naming the field bound, got {message:?}"
    );
}
