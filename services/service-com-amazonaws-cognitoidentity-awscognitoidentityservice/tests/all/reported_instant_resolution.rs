// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION every instant this service reports travels at, read off the raw response
//! body.
//!
//! RULE: every timestamp member of this service targets `DateType`
//! (`smithy_query(query="shape",shape="DateType")`) and goes on this service's JSON wire as
//! the protocol's default epoch-seconds NUMBER, which AWS writes at MILLISECOND precision: at
//! most three fractional digits. The host clock this emulator reads resolves finer than that,
//! so the rule is about what the ANSWER carries, not about which instant it names — a client
//! parsing the value with a millisecond-precision date type (the Java and JS SDK date types,
//! or any reader bounded to three fractional digits) loses data or fails outright on a wider
//! one, and a value it hands back is then a timestamp AWS never emitted.
//!
//! The rows span every member and reader the rule holds over: the identity pool's
//! `CreationDate` and `LastModifiedDate` on the create echo, the describe, the update echo and
//! a listing entry; the identity's own pair on `DescribeIdentity` and on a `ListIdentities`
//! entry; and `Credentials$Expiration` on the credential exchange — an instant in the FUTURE
//! rather than one just read off the clock.
//!
//! The body is read as TEXT: a parsed number is a binary float, and how many digits the
//! service WROTE is a fact about the text alone.
//!
//! The harness is `identity_pool_flow`'s: one shared engine behind the same
//! `MultiServiceRouter` the production router builds, with the roles a vend assumes seeded
//! into the IAM store of that same engine.

use serde_json::json;

use crate::identity_pool_flow::{Emulator, DEFAULT_REGION};

/// The most fractional digits an epoch-seconds instant of this service may carry.
const MAX_FRACTION_DIGITS: usize = 3;

/// The timestamp members every row below is asserted over.
const INSTANT_MEMBERS: [&str; 3] = ["CreationDate", "LastModifiedDate", "Expiration"];

/// Every value `member` carries in the raw response text `body`, as the digits the service
/// wrote. A response may carry the member more than once (a listing page), so all of them are
/// read.
fn written_instants(body: &str, member: &str) -> Vec<String> {
    let needle = format!("\"{member}\":");
    body.match_indices(&needle)
        .map(|(at, _)| {
            let rest = body[at + needle.len()..].trim_start();
            let end = rest
                .find(|character: char| {
                    !(character.is_ascii_digit() || matches!(character, '.' | '-' | '+' | 'e' | 'E'))
                })
                .unwrap_or(rest.len());
            rest[..end].to_string()
        })
        .collect()
}

/// Assert that every instant `body` reports is an epoch-seconds number with at most
/// [`MAX_FRACTION_DIGITS`] fractional digits, and that `body` reports at least `expected` of
/// them — so a row cannot pass by carrying no instant at all.
fn assert_millisecond_instants(case: &str, body: &str, expected: usize) {
    let mut seen = 0;
    for member in INSTANT_MEMBERS {
        for written in written_instants(body, member) {
            seen += 1;
            let parsed: f64 = written.parse().unwrap_or_else(|error| {
                panic!("case {case:?}: {member} is a number ({error}), got {written:?} in {body}")
            });
            assert!(
                parsed > 0.0,
                "case {case:?}: {member} names a real instant, got {written:?}"
            );
            let fraction = written.split_once('.').map_or("", |(_, digits)| digits);
            assert!(
                fraction.len() <= MAX_FRACTION_DIGITS,
                "case {case:?}: {member} carries at most {MAX_FRACTION_DIGITS} fractional \
                 digits, got {} in {written:?}",
                fraction.len()
            );
        }
    }
    assert_eq!(
        seen, expected,
        "case {case:?}: expected {expected} instants in the answer, got {seen} in {body}"
    );
}

/// RULE: every identity-pool reader writes the pool's two instants at millisecond precision.
#[tokio::test]
async fn every_identity_pool_answer_writes_its_instants_to_the_millisecond() {
    let emulator = Emulator::new();

    let created = emulator
        .ok_text(
            "CreateIdentityPool",
            &json!({
                "IdentityPoolName": "instant-resolution",
                "AllowUnauthenticatedIdentities": true,
            })
            .to_string(),
        )
        .await;
    assert_millisecond_instants("CreateIdentityPool", &created, 2);

    let pool_id = serde_json::from_str::<serde_json::Value>(&created)
        .ok()
        .and_then(|body| body["IdentityPoolId"].as_str().map(ToString::to_string))
        .unwrap_or_else(|| panic!("the create answers an IdentityPoolId: {created}"));

    let described = emulator
        .ok_text(
            "DescribeIdentityPool",
            &json!({"IdentityPoolId": &pool_id}).to_string(),
        )
        .await;
    assert_millisecond_instants("DescribeIdentityPool", &described, 2);

    let updated = emulator
        .ok_text(
            "UpdateIdentityPool",
            &json!({
                "IdentityPoolId": &pool_id,
                "IdentityPoolName": "instant-resolution-renamed",
                "AllowUnauthenticatedIdentities": true,
            })
            .to_string(),
        )
        .await;
    assert_millisecond_instants("UpdateIdentityPool", &updated, 2);

    let listed = emulator
        .ok_text("ListIdentityPools", &json!({"MaxResults": 60}).to_string())
        .await;
    assert_millisecond_instants("ListIdentityPools", &listed, 2);
}

/// RULE: the same resolution on the identity readers and on the instant a vended credential
/// expires at — an instant in the FUTURE, which no clock reading rounds for it.
#[tokio::test]
async fn every_identity_answer_writes_its_instants_to_the_millisecond() {
    let emulator = Emulator::new();
    let pool_id = emulator
        .pool_with_roles("instant-resolution-identities", true)
        .await;
    let identity_id = emulator.identity(&pool_id, None).await;

    let described = emulator
        .ok_text(
            "DescribeIdentity",
            &json!({"IdentityId": &identity_id}).to_string(),
        )
        .await;
    assert_millisecond_instants("DescribeIdentity", &described, 2);

    let listed = emulator
        .ok_text(
            "ListIdentities",
            &json!({"IdentityPoolId": &pool_id, "MaxResults": 60}).to_string(),
        )
        .await;
    assert_millisecond_instants("ListIdentities", &listed, 2);

    let (status, vended, _) = emulator
        .answered_text_in(
            DEFAULT_REGION,
            "GetCredentialsForIdentity",
            &json!({"IdentityId": &identity_id}).to_string(),
        )
        .await;
    assert_eq!(
        status, 200,
        "the guest exchange is served, got {status} with {vended}"
    );
    assert_millisecond_instants("GetCredentialsForIdentity", &vended, 1);
}
