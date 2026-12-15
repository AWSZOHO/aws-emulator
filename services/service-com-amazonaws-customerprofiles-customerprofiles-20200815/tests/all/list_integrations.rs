// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `ListIntegrations`: the listing of the integrations one domain
//! holds.
//!
//! The rules under test:
//!
//! 1. A listing of a domain reports every integration that domain holds and no other
//!    domain's, each entry projected from the SAME stored record a read of that one
//!    integration serves — so entry and read agree member for member — and it follows the
//!    store: a put adds an entry, a delete removes it, and reading changes nothing.
//! 2. The listing is paged by the arguments the model binds to the query string: a page
//!    holds at most `MaxResults` entries, `NextToken` resumes where the page stopped, the
//!    last page hands back none, and the whole walk reports every integration exactly once
//!    in the order it is keyed by.
//! 3. A listing of a domain that was never created is refused 404
//!    `ResourceNotFoundException`, worded as every operation addressing an integration of a
//!    domain words an absent domain; a domain holding no integration lists an empty set.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing and the create helpers are this crate's one test harness,
//! in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};

/// `DefaultExpirationDays` for the domains these cases create: inside the modelled 1..1098
/// range and neither bound, which the domain's own suites cover.
const EXPIRATION_DAYS: u32 = 90;

/// The error an absent domain is refused with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// `PutIntegration`: `PUT /domains/{DomainName}/integrations`, asserting it attached the
/// source.
async fn put_integration(emulator: &Emulator, domain: &str, uri: &str, body: Value) {
    let mut request = body;
    request["Uri"] = json!(uri);
    let (status, reported) = emulator
        .send(
            "PUT",
            &format!("/domains/{domain}/integrations"),
            Some(request),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {uri:?}: expected PutIntegration 200, got {status} {reported:?}"
    );
}

/// `GetIntegration`: `POST /domains/{DomainName}/integrations`.
async fn get_integration(emulator: &Emulator, domain: &str, uri: &str) -> (u16, Value) {
    emulator
        .post(
            &format!("/domains/{domain}/integrations"),
            json!({ "Uri": uri }),
        )
        .await
}

/// `DeleteIntegration`: `POST /domains/{DomainName}/integrations/delete`.
async fn delete_integration(emulator: &Emulator, domain: &str, uri: &str) -> (u16, Value) {
    emulator
        .post(
            &format!("/domains/{domain}/integrations/delete"),
            json!({ "Uri": uri }),
        )
        .await
}

/// `ListIntegrations`: `GET /domains/{DomainName}/integrations`, with the arguments the
/// model binds to the query string (`max-results`, `next-token`, `include-hidden`).
async fn list(
    emulator: &Emulator,
    domain: &str,
    max_results: Option<u32>,
    next_token: Option<&str>,
    include_hidden: Option<bool>,
) -> (u16, Value) {
    let mut query = Vec::new();
    if let Some(max) = max_results {
        query.push(format!("max-results={max}"));
    }
    if let Some(token) = next_token {
        query.push(format!("next-token={token}"));
    }
    if let Some(hidden) = include_hidden {
        query.push(format!("include-hidden={hidden}"));
    }
    let path = if query.is_empty() {
        format!("/domains/{domain}/integrations")
    } else {
        format!("/domains/{domain}/integrations?{}", query.join("&"))
    };
    emulator.send("GET", &path, None).await
}

/// One listing, asserting it succeeded, and answering the `Items` it reported and the
/// `NextToken` it handed back.
async fn page(
    emulator: &Emulator,
    case: &str,
    domain: &str,
    max_results: Option<u32>,
    next_token: Option<&str>,
) -> (Vec<Value>, Option<String>) {
    let (status, body) = list(emulator, domain, max_results, next_token, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListIntegrations 200, got {status} {body:?}"
    );
    let items = body
        .get("Items")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected an Items list, got {body:?}"))
        .clone();
    let token = body
        .get("NextToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    (items, token)
}

/// The `Uri`s one listing reported, in the order it reported them.
fn listed_uris(items: &[Value]) -> Vec<String> {
    items
        .iter()
        .map(|item| {
            item.get("Uri")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// The sources these suites attach, as (the `Uri` the integration reads, the rest of the
/// put). The rows differ along what a listing generalises over: the form of the source, the
/// mapping (one object type, a per-event-type map, the unstructured template), whether the
/// put states a scope, a role, event triggers or tags — so what a listing reports is not one
/// integration's answer.
fn sources() -> Vec<(&'static str, Value)> {
    vec![
        (
            "arn:aws:connect:us-east-1:000000000000:instance/6e2d8f30-7a1c-4b9e-8d35-2c6f0e9b4a18",
            json!({ "ObjectTypeName": "CTR" }),
        ),
        (
            "https://segment.example.invalid/webhook",
            json!({ "ObjectTypeNames": { "SegmentIdentify": "Segment_Identify" } }),
        ),
        (
            "s3://ingested-orders/inbound/",
            json!({
                "ObjectTypeName": "Shopify_Order",
                "Scope": "DOMAIN",
                "RoleArn": "arn:aws:iam::000000000000:role/sim-ingest",
                "EventTriggerNames": ["order-placed"],
                "Tags": { "team": "retail", "cost-center": "42" },
            }),
        ),
        (
            "s3://voice-recordings/transcripts/",
            // `_unstructured` is the template AWS ingests unstructured data through, which
            // `IsUnstructured` reports an integration of.
            json!({ "ObjectTypeName": "_unstructured" }),
        ),
        (
            "https://shopify.example.invalid/webhook",
            json!({
                "ObjectTypeNames": {
                    "ShopifyCreateOrders": "Shopify_Order",
                    "ShopifyUpdatedOrders": "Shopify_Order",
                },
            }),
        ),
    ]
}

/// RULE 1: the listing reports the stored record of every integration of the domain
/// addressed, and only of that domain.
#[tokio::test]
async fn a_listing_reports_every_stored_integration_of_the_domain() {
    let emulator = Emulator::new();
    emulator.create_domain("listeddom", EXPIRATION_DAYS).await;
    // A second domain holding a source of its own, so the listing is not reporting every
    // integration the account holds.
    emulator.create_domain("otherlisted", EXPIRATION_DAYS).await;
    put_integration(
        &emulator,
        "otherlisted",
        "s3://another-domains-source/",
        json!({ "ObjectTypeName": "CTR" }),
    )
    .await;

    // A domain holding nothing reports an empty set rather than refusing.
    let (items, token) = page(&emulator, "a domain holding none", "listeddom", None, None).await;
    assert!(
        items.is_empty() && token.is_none(),
        "case \"a domain holding none\": expected no entry and no NextToken, got {items:?} {token:?}"
    );

    let mut attached: Vec<&str> = Vec::new();
    for (uri, request) in sources() {
        put_integration(&emulator, "listeddom", uri, request).await;
        attached.push(uri);

        // Every integration attached so far is listed, keyed by the source it reads.
        let case = format!("after attaching {uri:?}");
        let (items, token) = page(&emulator, &case, "listeddom", Some(100), None).await;
        let mut expected = attached.clone();
        expected.sort_unstable();
        assert_eq!(
            listed_uris(&items),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            listed_uris(&items)
        );
        assert!(
            token.is_none(),
            "case {case:?}: expected no NextToken for a complete page, got {token:?}"
        );

        // Each entry is the record a read of that one integration serves: `Stats` is the
        // ingestion backlog the read of a single integration publishes and is no member of
        // a listed entry, so it is the one member dropped before the two are compared.
        for entry in &items {
            let listed_uri = entry
                .get("Uri")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: no Uri in {entry:?}"));
            let (status, mut read) = get_integration(&emulator, "listeddom", listed_uri).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected GetIntegration 200 for {listed_uri:?}, got {status} {read:?}"
            );
            if let Some(object) = read.as_object_mut() {
                object.remove("Stats");
            }
            assert_eq!(
                entry, &read,
                "case {case:?}: expected the entry for {listed_uri:?} to be the record the read \
                 serves, got {entry:?} against {read:?}"
            );
        }
    }

    // The other domain still reports only its own source, and the listing of it is
    // unaffected by everything attached beside it.
    let (items, _) = page(&emulator, "another domain", "otherlisted", Some(100), None).await;
    assert_eq!(
        listed_uris(&items),
        vec!["s3://another-domains-source/".to_string()],
        "case \"another domain\": expected only its own source, got {:?}",
        listed_uris(&items)
    );

    // A listing reports, so a second listing of an unchanged domain answers exactly the
    // same, and `IncludeHidden` names a set this service keeps nothing out of: every
    // integration it holds is one a put of the account's own attached.
    let (status, once) = list(&emulator, "listeddom", Some(100), None, None).await;
    for hidden in [None, Some(false), Some(true)] {
        let (status_again, again) = list(&emulator, "listeddom", Some(100), None, hidden).await;
        assert_eq!(
            (status, &once),
            (status_again, &again),
            "case \"include-hidden={hidden:?}\": expected the same listing, got {status_again} \
             {again:?}"
        );
    }
}

/// RULE 1, the half about following the store: a deleted integration is no longer listed,
/// and the entries beside it are untouched.
#[tokio::test]
async fn a_deleted_integration_leaves_the_listing() {
    let emulator = Emulator::new();
    emulator.create_domain("unlisteddom", EXPIRATION_DAYS).await;
    for (uri, request) in sources() {
        put_integration(&emulator, "unlisteddom", uri, request).await;
    }

    let mut remaining: Vec<String> = sources()
        .into_iter()
        .map(|(uri, _)| uri.to_string())
        .collect();
    remaining.sort();

    // Deleting them one at a time, each delete dropping exactly its own entry.
    for (uri, _) in sources() {
        let (status, deleted) = delete_integration(&emulator, "unlisteddom", uri).await;
        assert_eq!(
            status, 200,
            "case {uri:?}: expected DeleteIntegration 200, got {status} {deleted:?}"
        );
        remaining.retain(|held| held != uri);

        let case = format!("after deleting {uri:?}");
        let (items, _) = page(&emulator, &case, "unlisteddom", Some(100), None).await;
        assert_eq!(
            listed_uris(&items),
            remaining,
            "case {case:?}: expected {remaining:?}, got {:?}",
            listed_uris(&items)
        );
    }
}

/// RULE 2: the listing is paged, and a walk over every page reports each integration exactly
/// once in the order the listing keys them by.
///
/// The page sizes span the published 1..100 range of `MaxResults`: both bounds, a size
/// dividing the set, one that does not, and the request that states no size at all.
#[tokio::test]
async fn paging_a_listing_reports_every_integration_once() {
    let emulator = Emulator::new();
    emulator.create_domain("pageddom", EXPIRATION_DAYS).await;
    for (uri, request) in sources() {
        put_integration(&emulator, "pageddom", uri, request).await;
    }

    let mut expected: Vec<String> = sources()
        .into_iter()
        .map(|(uri, _)| uri.to_string())
        .collect();
    expected.sort();

    for page_size in [None, Some(1), Some(2), Some(3), Some(100)] {
        let case = format!("max-results={page_size:?}");
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // One request per entry plus the last page at worst, so a walk that does not
        // terminate is caught rather than looping.
        for _ in 0..=expected.len() {
            let (items, next) = page(&emulator, &case, "pageddom", page_size, token.as_deref()).await;
            if let Some(limit) = page_size {
                assert!(
                    items.len() <= limit as usize,
                    "case {case:?}: a page may not exceed its size, got {} entries",
                    items.len()
                );
            }
            walked.extend(listed_uris(&items));
            token = next;
            if token.is_none() {
                break;
            }
        }
        assert!(
            token.is_none(),
            "case {case:?}: expected the walk to end, got {token:?} still outstanding"
        );
        assert_eq!(
            walked, expected,
            "case {case:?}: expected every integration once in key order, got {walked:?}"
        );
    }
}

/// RULE 3: a listing of a domain that was never created is refused for that domain.
#[tokio::test]
async fn a_listing_of_an_absent_domain_is_refused() {
    let emulator = Emulator::new();
    emulator.create_domain("heldlistdom", EXPIRATION_DAYS).await;
    put_integration(
        &emulator,
        "heldlistdom",
        "s3://held-source/",
        json!({ "ObjectTypeName": "CTR" }),
    )
    .await;

    // The rows differ along the form of the absent domain's name and the paging arguments
    // the refused request carried.
    let rows: [(&str, &str, Option<u32>); 3] = [
        ("a domain that was never created", "absentlistdom", None),
        ("a hyphenated name, with a page size", "absent-list-dom-2", Some(1)),
        ("an underscored name, at the page size bound", "absent_list_3", Some(100)),
    ];
    for (case, domain, max_results) in rows {
        let (status, refused) = list(&emulator, domain, max_results, None, None).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404, got {status} {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            NOT_FOUND,
            "case {case:?}: expected {NOT_FOUND}, got {refused:?}"
        );
        let expected = format!("Domain with name {domain} could not be found.");
        assert_eq!(
            error_message(&refused),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            error_message(&refused)
        );
    }

    // The refusals changed nothing: the domain that does hold a source still lists it.
    let (items, _) = page(&emulator, "the held domain", "heldlistdom", Some(100), None).await;
    assert_eq!(
        listed_uris(&items),
        vec!["s3://held-source/".to_string()],
        "case \"the held domain\": expected its source still listed, got {:?}",
        listed_uris(&items)
    );
}
