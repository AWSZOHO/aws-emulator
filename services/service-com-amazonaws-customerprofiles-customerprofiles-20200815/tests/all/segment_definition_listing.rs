// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `ListSegmentDefinitions`, the listing that serves what
//! `CreateSegmentDefinition` stored.
//!
//! The rule under test: a listing of a domain-scoped collection reports exactly the
//! records the domain holds, each item projected from the SAME stored record the
//! single-resource read answers from, walked in a stable key order and handed out one page
//! of at most `MaxResults` items with the `NextToken` the next page resumes at; it writes
//! nothing, and a domain the service does not hold is `ResourceNotFoundException` (404)
//! rather than an empty page.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing and the create helpers are this crate's one test
//! harness, in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use service_com_amazonaws_customerprofiles_customerprofiles_20200815::state::service_segment_definition_names;

use crate::domain_profile_lifecycle::{error_code, Emulator};
use crate::profile_object_types::error_message;

/// The members `SegmentDefinitionItem` declares, from
/// `smithy_query(query="shape", shape="SegmentDefinitionItem")`: everything a listed item
/// carries, and therefore everything the listing must report exactly as the
/// single-definition read does.
const ITEM_MEMBERS: [&str; 7] = [
    "SegmentDefinitionName",
    "SegmentDefinitionArn",
    "DisplayName",
    "Description",
    "SegmentType",
    "CreatedAt",
    "Tags",
];

/// The members `SegmentDefinitionItem` does NOT declare, though `GetSegmentDefinition`
/// reports them: the criteria themselves and the sort. A listed item carrying one of them
/// would be reporting a member the shape has no room for.
const MEMBERS_OUTSIDE_THE_ITEM: [&str; 3] = ["SegmentGroups", "SegmentSqlQuery", "SegmentSort"];

/// `CreateSegmentDefinition` over the wire:
/// `POST /domains/{DomainName}/segment-definitions/{SegmentDefinitionName}`.
async fn create(emulator: &Emulator, domain: &str, name: &str, body: Value) -> (u16, Value) {
    emulator
        .post(&format!("/domains/{domain}/segment-definitions/{name}"), body)
        .await
}

/// `GetSegmentDefinition` over the wire:
/// `GET /domains/{DomainName}/segment-definitions/{SegmentDefinitionName}`.
async fn get(emulator: &Emulator, domain: &str, name: &str) -> (u16, Value) {
    emulator
        .send(
            "GET",
            &format!("/domains/{domain}/segment-definitions/{name}"),
            None,
        )
        .await
}

/// `ListSegmentDefinitions` over the wire:
/// `GET /domains/{DomainName}/segment-definitions`, with `query` carrying the pagination
/// arguments the operation binds to the query string (`max-results`, `next-token`).
async fn list(emulator: &Emulator, domain: &str, query: &str) -> (u16, Value) {
    emulator
        .send(
            "GET",
            &format!("/domains/{domain}/segment-definitions{query}"),
            None,
        )
        .await
}

/// The `SegmentDefinitionName`s of a listing response's `Items`, in the order reported.
fn item_names(body: &Value) -> Vec<String> {
    body.get("Items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    item.get("SegmentDefinitionName")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The listed item named `name`, or `None` when the listing did not report it.
fn item_named(body: &Value, name: &str) -> Option<Value> {
    body.get("Items")
        .and_then(Value::as_array)?
        .iter()
        .find(|item| item.get("SegmentDefinitionName").and_then(Value::as_str) == Some(name))
        .cloned()
}

/// One `SegmentGroups` body: the criteria of a classic definition, with `Include` stated.
fn segment_groups(include: &str, dimension_values: &[&str]) -> Value {
    json!({
        "Include": include,
        "Groups": [{
            "SourceType": "ALL",
            "Type": "ANY",
            "Dimensions": [{
                "ProfileAttributes": {
                    "FirstName": { "DimensionType": "INCLUSIVE", "Values": dimension_values },
                },
            }],
        }],
    })
}

/// The cases the listing is asserted over: definitions that differ along everything the
/// rule generalises over — which KIND of criteria they were created from (a segment-group
/// structure or a SQL query, which is what `SegmentType` follows from), whether they carry
/// a description, whether they carry tags, and how many tags that is.
fn definition_cases() -> Vec<(&'static str, Value)> {
    vec![
        (
            "Alpha_classic",
            json!({
                "DisplayName": "Alpha",
                "Description": "the first segment",
                "SegmentGroups": segment_groups("ALL", &["Ada"]),
                "Tags": { "team": "growth" },
            }),
        ),
        (
            "Beta-enhanced",
            json!({
                "DisplayName": "Beta",
                "SegmentSqlQuery": "select profile_id from profiles",
            }),
        ),
        (
            "Zeta_classic_untagged",
            json!({
                "DisplayName": "Zeta",
                "Description": "the last segment",
                "SegmentGroups": segment_groups("ANY", &["Grace", "Hopper"]),
            }),
        ),
        (
            "mid_enhanced_tagged",
            json!({
                "DisplayName": "Mid",
                "SegmentSqlQuery": "select profile_id from profiles where 1 = 1",
                "Tags": { "team": "growth", "tier": "gold", "owner": "analytics" },
            }),
        ),
    ]
}

/// Create every case of [`definition_cases`] in `domain`, returning the names the listing
/// must report (ascending `SegmentDefinitionName`) — the created ones beside the
/// definitions the service provisions with every domain, which a create neither adds to nor
/// displaces.
async fn seed(emulator: &Emulator, domain: &str) -> Vec<String> {
    let mut names: Vec<String> = service_segment_definition_names()
        .into_iter()
        .map(str::to_string)
        .collect();
    for (name, body) in definition_cases() {
        let (status, created) = create(emulator, domain, name, body).await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected CreateSegmentDefinition 200, got {status} {created:?}"
        );
        names.push(name.to_string());
    }
    names.sort();
    names
}

/// RULE: the listing reports exactly the definitions the domain holds, and reports each
/// one through the same stored record the single-definition read answers from — so every
/// member `SegmentDefinitionItem` declares equals what `GetSegmentDefinition` reports, and
/// no member outside that shape is reported.
#[tokio::test]
async fn the_listing_reports_each_definition_as_the_reader_does() {
    let emulator = Emulator::new();
    emulator.create_domain("listdom", 30).await;
    let expected = seed(&emulator, "listdom").await;

    let (status, listed) = list(&emulator, "listdom", "?max-results=500").await;
    assert_eq!(
        status, 200,
        "case \"every stored definition\": expected 200, got {status} {listed:?}"
    );
    assert_eq!(
        item_names(&listed),
        expected,
        "case \"every stored definition\": expected every definition once in name order, \
         got {:?}",
        item_names(&listed)
    );
    assert_eq!(
        listed.get("NextToken"),
        None,
        "case \"every stored definition\": the last page carries no NextToken, got {:?}",
        listed.get("NextToken")
    );

    for name in &expected {
        let item = item_named(&listed, name)
            .unwrap_or_else(|| panic!("case {name:?}: not listed in {listed:?}"));
        let (status, read) = get(&emulator, "listdom", name).await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected GetSegmentDefinition 200, got {status} {read:?}"
        );
        for member in ITEM_MEMBERS {
            assert_eq!(
                item.get(member),
                read.get(member),
                "case {name:?}: expected the listed {member} to equal the read's {:?}, \
                 got {:?}",
                read.get(member),
                item.get(member)
            );
        }
        for member in MEMBERS_OUTSIDE_THE_ITEM {
            assert_eq!(
                item.get(member),
                None,
                "case {name:?}: a listed item declares no {member}, got {:?}",
                item.get(member)
            );
        }
    }
}

/// RULE: the listing is a report — listing a domain's definitions changes nothing a later
/// caller sees, so the same call answers the same page again and the readers still serve
/// every definition.
#[tokio::test]
async fn listing_the_definitions_changes_nothing_a_later_caller_sees() {
    let emulator = Emulator::new();
    emulator.create_domain("stabledom", 30).await;
    let expected = seed(&emulator, "stabledom").await;

    let (first_status, first) = list(&emulator, "stabledom", "?max-results=500").await;
    let (second_status, second) = list(&emulator, "stabledom", "?max-results=500").await;
    assert_eq!(
        (first_status, second_status),
        (200, 200),
        "case \"a repeated listing\": expected 200 twice, got {first_status} and \
         {second_status}"
    );
    assert_eq!(
        first, second,
        "case \"a repeated listing\": expected the same page twice, got {first:?} then \
         {second:?}"
    );
    assert_eq!(
        item_names(&second),
        expected,
        "case \"a repeated listing\": expected every definition still listed, got {:?}",
        item_names(&second)
    );
}

/// RULE: the listing walks the domain's definitions in key order, hands back the cursor of
/// the first item that did not fit, and resumes exactly there — asserted over a set of
/// page sizes rather than one, including the modelled minimum and a size above the stored
/// count.
#[tokio::test]
async fn the_listing_pages_through_the_definitions_in_name_order() {
    let emulator = Emulator::new();
    emulator.create_domain("pagedom", 30).await;
    let held = seed(&emulator, "pagedom").await;

    // `MaxResults` is modelled range 1..500, so the page sizes below are its minimum, a
    // size that divides the stored count exactly, one that does not, the count itself and
    // its published maximum.
    for page_size in [1usize, 2, 3, held.len(), 500] {
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0usize;
        loop {
            let query = match &token {
                Some(cursor) => format!("?max-results={page_size}&next-token={cursor}"),
                None => format!("?max-results={page_size}"),
            };
            let (status, body) = list(&emulator, "pagedom", &query).await;
            assert_eq!(
                status, 200,
                "case \"page size {page_size}\": expected 200, got {status} {body:?}"
            );
            let page = item_names(&body);
            assert!(
                page.len() <= page_size,
                "case \"page size {page_size}\": a page must not exceed the requested size, \
                 got {page:?}"
            );
            seen.extend(page);
            pages += 1;
            assert!(
                pages <= held.len() + 1,
                "case \"page size {page_size}\": the cursor must terminate, got {seen:?}"
            );
            token = body
                .get("NextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            seen, held,
            "case \"page size {page_size}\": expected every definition once, in name order, \
             got {seen:?}"
        );
    }
}

/// RULE: a domain the service holds reports the definitions it holds — for a domain nobody
/// has created a definition in, exactly the set the service provisions with every domain —
/// while a domain the service does not hold is `ResourceNotFoundException` (404) with the
/// service's sentence for an absent domain; a pagination argument outside its modelled
/// bounds is `BadRequestException` (400).
#[tokio::test]
async fn the_listing_separates_an_empty_domain_from_an_absent_one() {
    let emulator = Emulator::new();
    emulator.create_domain("emptydom", 30).await;

    let (status, body) = list(&emulator, "emptydom", "").await;
    assert_eq!(
        status, 200,
        "case \"a domain holding no definitions of its own\": expected 200, got {status} {body:?}"
    );
    let provisioned: Vec<String> = service_segment_definition_names()
        .into_iter()
        .map(str::to_string)
        .collect();
    assert_eq!(
        item_names(&body),
        provisioned,
        "case \"a domain holding no definitions of its own\": expected the definitions the \
         service provisions, got {body:?}"
    );
    assert_eq!(
        body.get("NextToken"),
        None,
        "case \"a domain holding no definitions of its own\": expected no NextToken, got {:?}",
        body.get("NextToken")
    );

    let (status, body) = list(&emulator, "nosuchdomain", "").await;
    assert_eq!(
        status, 404,
        "case \"a domain that is not stored\": expected 404, got {status} {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceNotFoundException",
        "case \"a domain that is not stored\": expected ResourceNotFoundException, got {body:?}"
    );
    assert_eq!(
        error_message(&body),
        "Domain nosuchdomain is not found",
        "case \"a domain that is not stored\": expected the absent-domain sentence, got {body:?}"
    );

    // `MaxResults` is modelled range 1..500: each published bound is admitted and one past
    // each is refused before the handler runs.
    for (case, query, expected_status) in [
        ("the page size at its lower bound", "?max-results=1", 200),
        ("the page size at its upper bound", "?max-results=500", 200),
        ("a page size below the lower bound", "?max-results=0", 400),
        ("a page size above the upper bound", "?max-results=501", 400),
    ] {
        let (status, body) = list(&emulator, "emptydom", query).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected {expected_status}, got {status} {body:?}"
        );
        if expected_status == 400 {
            assert_eq!(
                error_code(&body),
                "BadRequestException",
                "case {case:?}: expected BadRequestException, got {body:?}"
            );
        }
    }
}

/// RULE: a definition is a resource of its domain, identified by the (domain, name) pair,
/// so one domain's listing reports only its own definitions.
#[tokio::test]
async fn one_domains_listing_reports_only_its_own_definitions() {
    let emulator = Emulator::new();
    emulator.create_domain("leftdom", 30).await;
    emulator.create_domain("rightdom", 30).await;

    let (status, created) = create(
        &emulator,
        "leftdom",
        "Shared_name",
        json!({
            "DisplayName": "Left",
            "SegmentGroups": segment_groups("ALL", &["Ada"]),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the left domain's definition\": expected 200, got {status} {created:?}"
    );
    let (status, created) = create(
        &emulator,
        "rightdom",
        "Other_name",
        json!({
            "DisplayName": "Right",
            "SegmentSqlQuery": "select profile_id from profiles",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the right domain's definition\": expected 200, got {status} {created:?}"
    );

    for (case, domain, own) in [
        ("the left domain", "leftdom", "Shared_name"),
        ("the right domain", "rightdom", "Other_name"),
    ] {
        // Its own definition beside the set the service provisions with every domain: what
        // belongs to ONE domain is what the caller created in it.
        let mut expected: Vec<String> = service_segment_definition_names()
            .into_iter()
            .map(str::to_string)
            .collect();
        expected.push(own.to_string());
        expected.sort();

        let (status, body) = list(&emulator, domain, "?max-results=500").await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} {body:?}"
        );
        assert_eq!(
            item_names(&body),
            expected,
            "case {case:?}: expected only its own definitions {expected:?}, got {:?}",
            item_names(&body)
        );
    }
}
