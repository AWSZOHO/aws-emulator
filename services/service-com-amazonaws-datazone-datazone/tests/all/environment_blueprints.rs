// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the ENVIRONMENT BLUEPRINTS a domain holds.
//!
//! Every case drives the service the way a client does — a real `restJson1` request
//! through the router — and uses only the response as evidence, so a handler answering
//! from a hardcoded value instead of from the store fails these tests.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. A domain holds the environment blueprints Amazon DataZone manages from the moment it
//!    is created, so `ListEnvironmentBlueprints` reports them in a domain nothing has
//!    written to: each with the service as its `provider`, the domain's own creation
//!    instant, an id of that domain's own, and the provisioning template location this
//!    emulator serves. Listing is a REPORT: it is the same answer however often it is
//!    called.
//! 2. The `name` and `managed` query members NARROW that listing: `name` reports the one
//!    blueprint registered under exactly that name, `managed` picks the blueprints Amazon
//!    DataZone manages or the ones a caller created, and the two together narrow by both.
//! 3. The listing is `@paginated` over the blueprints the domain holds: a `maxResults`
//!    page size reports at most that many, a `nextToken` resumes after the blueprint the
//!    page ended on, each blueprint is reported exactly once over the pages, and the last
//!    page carries no token. A page size outside the modelled range is refused.
//! 4. The template location a listed blueprint reports is an address of THIS emulator, and
//!    a call to it reads back the same blueprint — so the id a listing hands out resolves,
//!    and an id no domain holds does not.
//! 5. A listing or a read scoped to a domain this store does not serve is denied before
//!    anything else about the request is looked at, and a pagination token this service
//!    never issued is refused inside a domain it may list.

use crate::harness::{Answer, Emulator};
use serde_json::Value;

/// The `provider` every blueprint Amazon DataZone manages is published under.
const MANAGED_PROVIDER: &str = "Amazon DataZone";

/// The blueprints every domain is expected to hold, in the order the service registers
/// them. SOURCE: the catalog the emulator's own state module documents
/// (`crate::state::MANAGED_ENVIRONMENT_BLUEPRINTS`, itself sourced from the Amazon DataZone
/// user guide's blueprints page) — the custom AWS service blueprint an environment over
/// existing resources is created from, the data lake blueprint the data-source flows use
/// and the data warehouse blueprint beside them, so every rule below is asserted over the
/// whole catalog rather than over the one name a caller happens to look for.
const MANAGED_BLUEPRINTS: [&str; 3] =
    ["CustomAwsService", "DefaultDataLake", "DefaultDataWarehouse"];

/// The DNS zones AWS publishes its own endpoints in: a location this emulator reports must
/// name none of them, because this emulator answers at none of them.
const FOREIGN_HOST_MARKERS: [&str; 3] = [".on.aws", ".amazonaws.com", ".api.aws"];

/// The path a domain's blueprint listing is served at.
fn listing_path(domain: &str) -> String {
    format!("/v2/domains/{domain}/environment-blueprints")
}

/// The `items` of a listing, as the array the answer carries (empty when it carries none).
fn items(answer: &Answer) -> Vec<Value> {
    answer
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The `name` of every item of a listing, in the order they were reported.
fn names(answer: &Answer) -> Vec<String> {
    items(answer)
        .iter()
        .map(|item| {
            item.get("name")
                .and_then(Value::as_str)
                .unwrap_or("<absent>")
                .to_string()
        })
        .collect()
}

/// The `id` of every item of a listing, in the order they were reported.
fn ids(answer: &Answer) -> Vec<String> {
    items(answer)
        .iter()
        .map(|item| {
            item.get("id")
                .and_then(Value::as_str)
                .unwrap_or("<absent>")
                .to_string()
        })
        .collect()
}

/// The `provisioningProperties.cloudFormation.templateUrl` of one reported blueprint, or
/// `"<absent>"` so an assertion says which report carried none.
fn template_url(item: &Value) -> String {
    item.get("provisioningProperties")
        .and_then(|properties| properties.get("cloudFormation"))
        .and_then(|cloud_formation| cloud_formation.get("templateUrl"))
        .and_then(Value::as_str)
        .unwrap_or("<absent>")
        .to_string()
}

/// The PATH of an absolute URL this emulator published, which is how a client addresses it
/// here.
fn path_of(url: &str) -> String {
    let after_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    match after_scheme.find('/') {
        Some(at) => after_scheme[at..].to_string(),
        None => "/".to_string(),
    }
}

/// Whether `id` satisfies `EnvironmentBlueprintId`'s modelled pattern
/// `^[a-zA-Z0-9_-]{1,36}$` (smithy_query shape="EnvironmentBlueprintId").
fn is_blueprint_id(id: &str) -> bool {
    (1..=36).contains(&id.chars().count())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// The epoch SECOND a reported instant names, whichever wire form the member carries it in:
/// an epoch-seconds number, or the RFC 3339 string a member declaring
/// `@timestampFormat("date-time")` travels as. `None` for an absent member, so a comparison
/// against an absent one still fails.
fn reported_instant(value: Option<&Value>) -> Option<i64> {
    match value {
        Some(Value::Number(seconds)) => seconds.as_i64(),
        Some(Value::String(text)) => ::aws_smithy_types::DateTime::from_str(
            text,
            ::aws_smithy_types::date_time::Format::DateTime,
        )
        .ok()
        .map(|at| at.secs()),
        _ => None,
    }
}

#[tokio::test]
async fn every_domain_is_born_holding_the_blueprints_amazon_datazone_manages() {
    let dz = Emulator::new();
    // Two domains created independently: the catalog is in both, which is what "every
    // domain holds them" means, and neither domain's blueprints are the other's.
    let first = dz.available_domain("blueprint-catalog-one").await;
    let second = dz.available_domain("blueprint-catalog-two").await;

    let mut by_domain: Vec<(String, Vec<String>)> = Vec::new();
    for domain in [&first, &second] {
        let read_domain = dz.call("GET", &format!("/v2/domains/{domain}"), None).await;
        let domain_created_at = read_domain.body.get("createdAt").cloned();

        // No create of a blueprint is called in this test at all: the listing is the first
        // call that mentions one.
        let listed = dz.call("GET", &listing_path(domain), None).await;
        assert_eq!(
            listed.status, 200,
            "case {domain:?}: expected 200 from ListEnvironmentBlueprints with no create, \
             got {} {:?}",
            listed.status, listed.body
        );
        assert_eq!(
            names(&listed),
            MANAGED_BLUEPRINTS.to_vec(),
            "case {domain:?}: expected the managed catalog, got {:?}",
            listed.body
        );

        for item in items(&listed) {
            let name = item
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("<absent>")
                .to_string();
            let case = format!("{domain}/{name}");
            let id = item
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("<absent>")
                .to_string();
            assert!(
                is_blueprint_id(&id),
                "case {case:?}: expected an id the model admits, got {id:?}"
            );
            assert_eq!(
                item.get("provider").and_then(Value::as_str),
                Some(MANAGED_PROVIDER),
                "case {case:?}: expected the service as the provider, got {item:?}"
            );
            assert!(
                item.get("description")
                    .and_then(Value::as_str)
                    .is_some_and(|text| !text.is_empty()),
                "case {case:?}: expected the blueprint's description, got {item:?}"
            );
            // Registered WITH the domain, not minted by this listing. The domain reports its
            // own instant as an epoch-seconds number (`CreatedAt` carries no
            // `@timestampFormat`) and a blueprint summary reports it as a date-time string
            // (`EnvironmentBlueprintSummary$createdAt` declares `date-time`,
            // `smithy_query(query="shape",shape="EnvironmentBlueprintSummary")`), so the two
            // are compared as the INSTANT each names.
            assert_eq!(
                reported_instant(item.get("createdAt")),
                reported_instant(domain_created_at.as_ref()),
                "case {case:?}: expected the domain's own creation instant, got {item:?}"
            );
            assert_eq!(
                reported_instant(item.get("updatedAt")),
                reported_instant(domain_created_at.as_ref()),
                "case {case:?}: expected the same instant for updatedAt, got {item:?}"
            );
            // The only `BlueprintCategory` member the model declares is the one a caller
            // may ask a create for, so a managed blueprint carries none.
            assert!(
                item.get("blueprintCategory").is_none(),
                "case {case:?}: expected no blueprintCategory, got {item:?}"
            );
            let url = template_url(&item);
            assert!(
                url.contains(domain.as_str()) && url.contains(&id),
                "case {case:?}: expected the template location to name this blueprint of \
                 this domain, got {url:?}"
            );
            for marker in FOREIGN_HOST_MARKERS {
                assert!(
                    !url.contains(marker),
                    "case {case:?}: a reported location must name no AWS host, got {url:?}"
                );
            }
        }

        // A listing is a REPORT: calling it again answers the same blueprints, with the
        // same ids, so nothing about the domain was changed by reading it.
        let again = dz.call("GET", &listing_path(domain), None).await;
        assert_eq!(
            (again.status, ids(&again), names(&again)),
            (200, ids(&listed), names(&listed)),
            "case {domain:?}: a second listing must report the same blueprints, got {} {:?}",
            again.status,
            again.body
        );
        by_domain.push((domain.to_string(), ids(&listed)));
    }

    // The blueprints of one domain are that domain's own resources: no id is shared.
    let (first_domain, first_ids) = &by_domain[0];
    let (second_domain, second_ids) = &by_domain[1];
    assert!(
        first_ids.iter().all(|id| !second_ids.contains(id)),
        "expected {first_domain} and {second_domain} to hold blueprints of their own, got \
         {first_ids:?} and {second_ids:?}"
    );
}

#[tokio::test]
async fn the_name_and_managed_filters_narrow_the_listing() {
    let dz = Emulator::new();
    let domain = dz.available_domain("blueprint-filters").await;

    // The rows differ along which filter is applied and what it asks for: each name in the
    // catalog, a well-formed name no blueprint carries, the same name in another case
    // (a blueprint is addressed by the whole name it is registered under), each side of
    // the `managed` flag, and the two filters together.
    let cases: Vec<(&str, String, Vec<&str>)> = vec![
        ("no filter", String::new(), MANAGED_BLUEPRINTS.to_vec()),
        (
            "the data lake blueprint by name",
            "?name=DefaultDataLake".to_string(),
            vec!["DefaultDataLake"],
        ),
        (
            "the data warehouse blueprint by name",
            "?name=DefaultDataWarehouse".to_string(),
            vec!["DefaultDataWarehouse"],
        ),
        (
            "the custom AWS service blueprint by name",
            "?name=CustomAwsService".to_string(),
            vec!["CustomAwsService"],
        ),
        (
            "the custom AWS service blueprint among the managed ones",
            "?managed=true&name=CustomAwsService".to_string(),
            vec!["CustomAwsService"],
        ),
        (
            "a name no blueprint carries",
            "?name=NotABlueprint".to_string(),
            Vec::new(),
        ),
        (
            "a catalog name in another case",
            "?name=defaultdatalake".to_string(),
            Vec::new(),
        ),
        (
            "the blueprints the service manages",
            "?managed=true".to_string(),
            MANAGED_BLUEPRINTS.to_vec(),
        ),
        (
            "the blueprints a caller created",
            "?managed=false".to_string(),
            Vec::new(),
        ),
        (
            "both filters, satisfied together",
            "?managed=true&name=DefaultDataLake".to_string(),
            vec!["DefaultDataLake"],
        ),
        (
            "both filters, one of them not",
            "?managed=false&name=DefaultDataLake".to_string(),
            Vec::new(),
        ),
    ];

    for (case, query, expected) in cases {
        let answer = dz
            .call("GET", &format!("{}{query}", listing_path(&domain)), None)
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200, got {} {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            names(&answer),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answer.body
        );
        assert!(
            answer.body.get("nextToken").is_none(),
            "case {case:?}: a page that reports everything left carries no token, got {:?}",
            answer.body
        );
    }
}

#[tokio::test]
async fn a_page_size_pages_through_the_blueprints_without_repeating_one() {
    let dz = Emulator::new();
    let domain = dz.available_domain("blueprint-paging").await;

    // One blueprint per page: every page reports at most its size, the token resumes after
    // the blueprint the page ended on, and the pages together report each blueprint once.
    let mut collected: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    for page in 0..MANAGED_BLUEPRINTS.len() + 1 {
        let mut uri = format!("{}?maxResults=1", listing_path(&domain));
        if let Some(carried) = &token {
            uri = format!("{uri}&nextToken={carried}");
        }
        let answer = dz.call("GET", &uri, None).await;
        assert_eq!(
            answer.status, 200,
            "case page {page}: expected 200, got {} {:?}",
            answer.status, answer.body
        );
        let reported = names(&answer);
        assert!(
            reported.len() <= 1,
            "case page {page}: expected at most the page size, got {reported:?}"
        );
        collected.extend(reported);
        token = answer
            .body
            .get("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if token.is_none() {
            break;
        }
    }
    assert!(
        token.is_none(),
        "expected the last page of the catalog to carry no token, got {token:?}"
    );
    assert_eq!(
        collected,
        MANAGED_BLUEPRINTS.to_vec(),
        "expected the pages together to report each blueprint exactly once, got {collected:?}"
    );

    // The published bounds of the modelled `maxResults` range (1..50): each is accepted,
    // and a value past either end is refused by the request boundary.
    for (case, size, accepted) in [
        ("the bottom of the range", 1, true),
        ("the top of the range", 50, true),
        ("below the range", 0, false),
        ("above the range", 51, false),
    ] {
        let answer = dz
            .call(
                "GET",
                &format!("{}?maxResults={size}", listing_path(&domain)),
                None,
            )
            .await;
        if accepted {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected maxResults={size} to be accepted, got {} {:?}",
                answer.status, answer.body
            );
        } else {
            assert_eq!(
                (answer.status, answer.error_code.as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected maxResults={size} to be refused, got {} {:?}",
                answer.status,
                answer.body
            );
        }
    }
    // A page size at the top of the range reports the whole catalog in one page.
    let whole = dz
        .call("GET", &format!("{}?maxResults=50", listing_path(&domain)), None)
        .await;
    assert_eq!(
        names(&whole),
        MANAGED_BLUEPRINTS.to_vec(),
        "expected one page to report the whole catalog, got {:?}",
        whole.body
    );
}

#[tokio::test]
async fn a_listed_blueprint_reads_back_at_the_address_its_template_location_names() {
    // The rows differ along the endpoint this emulator answers on, because the location a
    // response reports has to follow whichever one the caller reached it at.
    for base in [
        "https://127.0.0.1:9297",
        smithy_server_runtime::UNSERVED_URL_BASE,
    ] {
        let dz = Emulator::served_at(base);
        let domain = dz.available_domain("blueprint-read-back").await;
        let listed = dz.call("GET", &listing_path(&domain), None).await;
        assert_eq!(
            listed.status, 200,
            "case {base:?}: expected 200 from the listing, got {} {:?}",
            listed.status, listed.body
        );

        for item in items(&listed) {
            let name = item
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("<absent>")
                .to_string();
            let case = format!("{base}/{name}");
            let id = item
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("<absent>")
                .to_string();
            let url = template_url(&item);
            assert!(
                url.starts_with(base.trim_end_matches('/')),
                "case {case:?}: expected the location to name this emulator's endpoint \
                 ({base:?}), got {url:?}"
            );

            // The address the listing published, followed: it answers the SAME blueprint,
            // so the id a listing hands out resolves here.
            let read = dz.call("GET", &path_of(&url), None).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: expected the published location {url:?} to be served here, \
                 got {} {:?}",
                read.status, read.body
            );
            assert_eq!(
                (read.s("id"), read.s("name"), read.s("provider")),
                (id.clone(), name.clone(), MANAGED_PROVIDER.to_string()),
                "case {case:?}: expected the same blueprint, got {:?}",
                read.body
            );
            for member in ["description", "createdAt", "updatedAt"] {
                assert_eq!(
                    read.body.get(member).cloned(),
                    item.get(member).cloned(),
                    "case {case:?}: expected the read to report the same {member} as the \
                     listing, got {:?}",
                    read.body.get(member)
                );
            }
            assert_eq!(
                template_url(&read.body),
                url,
                "case {case:?}: expected the read to report the same location, got {:?}",
                read.body
            );
        }

        // An id this domain holds no blueprint under is a miss, whether it was never
        // minted or belongs to another domain.
        let other = dz.available_domain("blueprint-read-back-other").await;
        let foreign = ids(&dz.call("GET", &listing_path(&other), None).await)
            .first()
            .cloned()
            .unwrap_or_default();
        for (case, identifier) in [
            ("an id nothing minted", "nosuchblueprint".to_string()),
            ("a blueprint of another domain", foreign),
        ] {
            let answer = dz
                .call(
                    "GET",
                    &format!("{}/{identifier}", listing_path(&domain)),
                    None,
                )
                .await;
            assert_eq!(
                (
                    answer.status,
                    answer.error_code.as_str(),
                    answer.s("message")
                ),
                (
                    404,
                    "ResourceNotFoundException",
                    "Environment blueprint not found".to_string()
                ),
                "case {base:?}/{case:?}: expected the modelled miss, got {} {:?}",
                answer.status,
                answer.body
            );
        }
    }
}

#[tokio::test]
async fn a_blueprint_call_outside_a_served_domain_is_denied_and_a_foreign_token_refused() {
    let dz = Emulator::new();
    let domain = dz.available_domain("blueprint-scope").await;
    let known = ids(&dz.call("GET", &listing_path(&domain), None).await)
        .first()
        .cloned()
        .unwrap_or_default();

    // The rows differ along the FORM of a domain identifier `DomainId`'s modelled pattern
    // `^dzd[-_][a-zA-Z0-9_-]{1,36}$` admits, so nothing refuses them before a handler runs,
    // crossed with the two calls and with what else the request carries.
    for unserved in [
        "dzd_noblueprintdomain0".to_string(),
        "dzd-noblueprintdomain1".to_string(),
        "dzd_b".to_string(),
        format!("dzd_{}", "b".repeat(36)),
    ] {
        for (operation, uri) in [
            ("ListEnvironmentBlueprints", listing_path(&unserved)),
            (
                "ListEnvironmentBlueprints",
                format!("{}?name=DefaultDataLake&maxResults=1", listing_path(&unserved)),
            ),
            (
                "GetEnvironmentBlueprint",
                format!("{}/{known}", listing_path(&unserved)),
            ),
        ] {
            let answer = dz.call("GET", &uri, None).await;
            assert_eq!(
                (
                    answer.status,
                    answer.error_code.as_str(),
                    answer.s("message")
                ),
                (
                    403,
                    "AccessDeniedException",
                    format!("User is not permitted to perform operation: {operation}")
                ),
                "case {unserved:?} through {operation}: expected the modelled denial, got {} \
                 {:?}",
                answer.status,
                answer.body
            );
            assert!(
                answer.body.get("items").is_none(),
                "case {unserved:?} through {operation}: a denied call reports no page, got \
                 {:?}",
                answer.body
            );
        }
    }

    // Inside a domain the caller may list, a token that is not an encoding this service
    // produced is invalid input. The rows differ along how the value fails to be one of
    // this service's tokens: not hex at all, hex of an odd length, and the longest value
    // `PaginationToken`'s modelled length admits.
    for token in ["notatoken".to_string(), "abc".to_string(), "a".repeat(8192)] {
        let answer = dz
            .call(
                "GET",
                &format!("{}?nextToken={token}", listing_path(&domain)),
                None,
            )
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, "ValidationException"),
            "case a token of {} chars: expected the modelled refusal, got {} {:?}",
            token.len(),
            answer.status,
            answer.body
        );
    }
}
