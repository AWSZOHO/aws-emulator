// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the two sentences `ListRuleBasedMatches` and `SearchProfiles` refuse
//! a request with, and for the one thing each of them states.
//!
//! The rules under test:
//!
//! * a value outside the `@range` of the member it was sent for is refused in AWS's
//!   validation envelope with the clause QUOTING the value the request carried —
//!   `Value '<v>' at '<member>' failed to satisfy constraint: Member must have value greater
//!   than or equal to <bound>` — for every operation of this service that is not on its
//!   recommender surface (the one surface whose clauses state no value, pinned by
//!   `recommender_surface_refusal_form`);
//! * a call a domain's own configuration does not put the process behind in place is refused
//!   in this service's OPERATION-NAMED form — the operation shape's own name, then the
//!   reason — which names no resource at all;
//! * a domain the service does not hold is reported in the sentence the SURFACE the
//!   operation belongs to words that absence with: the profile collection's
//!   account-bearing, member-named one for the listings reached under it.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing and the create helpers are this crate's one test harness,
//! in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};

/// The error shape every refusal of an input is answered as
/// (`smithy_query(query="operation", operation="ListRuleBasedMatches")`: `BadRequestException`,
/// `httpError` 400).
const BAD_REQUEST: &str = "BadRequestException";

/// AWS's validation envelope over one clause, quoting the value the request carried.
fn one_error(value: &str, member: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: {requirement}"
    )
}

/// The requirement half a value below the member's `@range` floor is refused with.
fn at_least(bound: i64) -> String {
    format!("Member must have value greater than or equal to {bound}")
}

/// The requirement half a value above the member's `@range` ceiling is refused with.
fn at_most(bound: i64) -> String {
    format!("Member must have value less than or equal to {bound}")
}

/// `ListRuleBasedMatches`: `GET /domains/{DomainName}/profiles/ruleBasedMatches`.
async fn rule_based_matches(emulator: &Emulator, domain: &str, query: &str) -> (u16, Value) {
    emulator
        .send(
            "GET",
            &format!("/domains/{domain}/profiles/ruleBasedMatches{query}"),
            None,
        )
        .await
}

/// `SearchProfiles`: `POST /domains/{DomainName}/profiles/search`, carrying the two members
/// the model marks `@required` so the page size is the only thing under test.
async fn search_profiles(emulator: &Emulator, domain: &str, query: &str) -> (u16, Value) {
    emulator
        .send(
            "POST",
            &format!("/domains/{domain}/profiles/search{query}"),
            Some(json!({ "KeyName": "_account", "Values": ["ACCT-1"] })),
        )
        .await
}

/// RULE: a page size outside its modelled `@range` is refused with the value the request
/// carried quoted in front of the member, on both of the paginated reads of a domain's
/// profiles that the recommender surface does not cover — and a page size ON either
/// published bound is served.
///
/// The rows span the whole range of `maxSize100` (`@range` min 1 max 100, behind
/// `ListRuleBasedMatches$MaxResults` and `SearchProfiles$MaxResults`, per
/// `smithy_query(query="operation", operation="ListRuleBasedMatches,SearchProfiles")`): each
/// published bound, one past each of them, and values further outside in both directions.
#[tokio::test]
async fn a_page_size_outside_its_range_is_refused_quoting_the_value() {
    let emulator = Emulator::new();
    // Rule-based matching is enabled, so an ACCEPTED page size reaches the listing rather
    // than the refusal the second test pins.
    emulator
        .post(
            "/domains/pagedom",
            json!({
                "DefaultExpirationDays": 90,
                "RuleBasedMatching": {
                    "Enabled": true,
                    "MatchingRules": [{ "Rule": ["EmailAddress"] }],
                },
            }),
        )
        .await;

    // (the page size as the query carries it, the clause it is refused with, or `None` for a
    // size inside the range)
    let rows: Vec<(&str, Option<String>)> = vec![
        ("0", Some(at_least(1))),
        ("-1", Some(at_least(1))),
        ("-100", Some(at_least(1))),
        ("1", None),
        ("50", None),
        ("100", None),
        ("101", Some(at_most(100))),
        ("1000", Some(at_most(100))),
    ];

    for (submitted, requirement) in rows {
        for operation in ["ListRuleBasedMatches", "SearchProfiles"] {
            let query = format!("?max-results={submitted}");
            let (status, body) = match operation {
                "ListRuleBasedMatches" => rule_based_matches(&emulator, "pagedom", &query).await,
                _ => search_profiles(&emulator, "pagedom", &query).await,
            };
            let case = format!("{operation} with max-results={submitted}");
            match &requirement {
                Some(requirement) => {
                    assert_eq!(
                        (status, error_code(&body)),
                        (400, BAD_REQUEST),
                        "case {case:?}: expected 400 {BAD_REQUEST}, got {status} {body:?}"
                    );
                    let expected = one_error(submitted, "maxResults", requirement);
                    assert_eq!(
                        error_message(&body),
                        expected,
                        "case {case:?}: expected the message {expected:?}, got {:?}",
                        error_message(&body)
                    );
                }
                None => assert_eq!(
                    status, 200,
                    "case {case:?}: expected the page size to be served, got {status} {body:?}"
                ),
            }
        }
    }
}

/// RULE: the refusal of a listing whose process the domain has not enabled states the
/// OPERATION's own name and the reason, and names no resource — so the sentence is the same
/// whatever the domain is called, and enabling the process on that same domain serves the
/// listing.
///
/// The rows differ in the one thing the sentence could have carried but does not: the
/// `DomainName` the request's URI label names, across the spread of the modelled `name`
/// charset (`^[a-zA-Z0-9_-]+$`, length 1..64).
#[tokio::test]
async fn the_disabled_listing_refusal_names_the_operation_and_no_resource() {
    let emulator = Emulator::new();
    let expected = "ListRuleBasedMatches failed due to Rule Based Matching not enabled";

    for domain in ["a", "Plain", "with_under-scores", &"d".repeat(64)] {
        emulator.create_domain(domain, 90).await;
        let (status, body) = rule_based_matches(&emulator, domain, "").await;
        assert_eq!(
            (status, error_code(&body)),
            (400, BAD_REQUEST),
            "case {domain:?}: expected 400 {BAD_REQUEST}, got {status} {body:?}"
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {domain:?}: expected the message {expected:?}, got {:?}",
            error_message(&body)
        );
    }

    // The same domain, with the matching enabled: the listing is served, so the refusal is
    // about the configuration and not about the request.
    let (status, body) = emulator
        .send(
            "PUT",
            "/domains/Plain",
            Some(json!({
                "DefaultExpirationDays": 90,
                "RuleBasedMatching": {
                    "Enabled": true,
                    "MatchingRules": [{ "Rule": ["EmailAddress"] }],
                },
            })),
        )
        .await;
    assert_eq!(status, 200, "UpdateDomain: got {status} {body:?}");
    let (status, body) = rule_based_matches(&emulator, "Plain", "").await;
    assert_eq!(
        status, 200,
        "with the matching enabled: expected the listing to be served, got {status} {body:?}"
    );
}

/// RULE: the listing is reached under a domain's PROFILE COLLECTION and names no individual
/// profile, so it reports a domain the service does not hold in that surface's sentence — the
/// one naming the input MEMBER and the account the lookup ran in, which `CreateProfile` and
/// `SearchProfiles` answer with — and not in the one the operations addressing the DOMAIN
/// resource use.
///
/// The rows differ along what the sentence interpolates: the `DomainName`, at both modelled
/// bounds of `name` (@length 1..64, @pattern `^[a-zA-Z0-9_-]+$`, per
/// `smithy_query(query="operation", operation="ListRuleBasedMatches")`), across its charset,
/// and for a name the store held until it was deleted.
#[tokio::test]
async fn an_absent_domain_is_reported_in_the_profile_collection_sentence() {
    let emulator = Emulator::new();
    emulator.create_domain("goneadom", 90).await;
    let (status, body) = emulator.send("DELETE", "/domains/goneadom", None).await;
    assert_eq!(status, 200, "setup: expected DeleteDomain 200, got {status} {body:?}");

    // (case, the DomainName the request carries)
    let rows: Vec<(&str, String)> = vec![
        ("the shortest name the model allows", "a".to_string()),
        ("the longest name the model allows", "d".repeat(64)),
        ("a name using the charset's underscore and hyphen", "no_such-dom_7".to_string()),
        ("a name the store held until it was deleted", "goneadom".to_string()),
    ];

    for (case, domain) in &rows {
        let (status, body) = rule_based_matches(&emulator, domain, "").await;
        assert_eq!(
            (status, error_code(&body)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected 404 ResourceNotFoundException, got {status} {body:?}"
        );
        // The account comes from the emulator's own account contract, never from a literal.
        let expected = format!(
            "DomainName {domain} is not found in account {}",
            engine::emulator_account_id()
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected the account-bearing sentence {expected:?}, got {:?}",
            error_message(&body)
        );

        // The operation that addresses the DOMAIN resource words the SAME absence its own
        // way, so the sentence above is the surface's and not the service's only one.
        let (status, read) = emulator
            .send("GET", &format!("/domains/{domain}"), None)
            .await;
        assert_eq!(
            (status, error_message(&read)),
            (404, format!("Domain {domain} is not found").as_str()),
            "case {case:?}: expected the domain-resource wording on GetDomain, got \
             {status} {read:?}"
        );
    }
}
