// SPDX-License-Identifier: CC0-1.0

//! `ListDestinations`, end to end over HTTP.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch`
//! with a signed `http::Request` — so what is asserted is what an SDK client sees, not
//! a handler return value.
//!
//! The rules under test, each asserted over a SET of inputs rather than one recorded
//! request:
//!
//! * paging enumerates every stored destination exactly once, in one stable order,
//!   whatever the page size — and mints a `NextToken` only while a further page exists;
//! * a listed entry reports the destination the store holds, member for member the same
//!   as the single-resource reader, including a member the create left out;
//! * a create, an update and a delete are all observable through this reader;
//! * a `NextToken` this service did not issue is refused.

use http::{Method, StatusCode};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The ONE wire harness this crate's suites share.
use super::destination_and_wireless_device_lifecycle::{call, error_code, router, ACCOUNT, REGION};

/// `MaxResults`' published range on `ListDestinations`.
/// Source: `smithy_query(query="operation", operation="ListDestinations")`.
const MAX_RESULTS_MIN: i64 = 0;
const MAX_RESULTS_MAX: i64 = 250;

/// How many destinations the paging cases enumerate.
const STORED: usize = 6;

/// The role every seeded destination carries.
const ROLE: &str = "arn:aws:iam::000000000000:role/listed-destination-role";

async fn create_destination(router: &MultiServiceRouter, body: Value) -> (StatusCode, Value) {
    call(router, Method::POST, "/destinations", Some(body)).await
}

/// Seed one destination, panicking on anything but 201.
async fn seed(router: &MultiServiceRouter, name: &str) {
    let (status, body) = create_destination(
        router,
        json!({
            "Name": name,
            "ExpressionType": "RuleName",
            "Expression": format!("{name}-rule"),
            "RoleArn": ROLE,
        }),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "seed {name}: expected 201 from CreateDestination, got {status} {body}"
    );
}

/// Every entry the list serves, walked page by page at `max_results` (0 meaning "no
/// caller-supplied page size"), plus the number of pages it took.
async fn walk(router: &MultiServiceRouter, max_results: i64) -> (Vec<Value>, usize) {
    let mut entries = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0;
    loop {
        let mut uri = format!("/destinations?maxResults={max_results}");
        if let Some(token) = &token {
            uri.push_str(&format!("&nextToken={token}"));
        }
        let (status, body) = call(router, Method::GET, &uri, None).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case maxResults={max_results}: expected 200, got {status} {body}"
        );
        pages += 1;
        let page = body["DestinationList"]
            .as_array()
            .unwrap_or_else(|| panic!("case maxResults={max_results}: no list in {body}"));
        if max_results > 0 {
            assert!(
                page.len() <= max_results as usize,
                "case maxResults={max_results}: a page returned {} entries",
                page.len()
            );
        }
        entries.extend(page.iter().cloned());
        token = body["NextToken"].as_str().map(str::to_string);
        if token.is_none() {
            return (entries, pages);
        }
        assert!(
            pages <= STORED + 2,
            "case maxResults={max_results}: pagination did not terminate"
        );
    }
}

/// The `Name` of every entry a walk returned.
fn names(entries: &[Value]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| {
            entry["Name"]
                .as_str()
                .unwrap_or_else(|| panic!("no Name in {entry}"))
                .to_string()
        })
        .collect()
}

/// Paging serves every stored destination exactly once, in the same name order, at every
/// page size — including the published bounds of `MaxResults`.
#[tokio::test]
async fn paging_serves_every_destination_exactly_once() {
    let router = router();
    let mut created: Vec<String> = Vec::new();
    for index in 0..STORED {
        // The names are deliberately NOT created in sorted order, so a list that merely
        // echoed insertion order would differ from the name order asserted below.
        let name = format!("Listed{}", (STORED - 1 - index));
        seed(&router, &name).await;
        created.push(name);
    }
    created.sort();

    for max_results in [
        MAX_RESULTS_MIN,
        1,
        2,
        STORED as i64 - 1,
        STORED as i64,
        STORED as i64 + 1,
        MAX_RESULTS_MAX,
    ] {
        let (entries, pages) = walk(&router, max_results).await;
        assert_eq!(
            names(&entries),
            created,
            "case maxResults={max_results}: expected every destination exactly once in \
             name order, got {:?}",
            names(&entries)
        );
        let expected_pages = if max_results == 0 {
            1
        } else {
            STORED.div_ceil(max_results as usize)
        };
        assert_eq!(
            pages, expected_pages,
            "case maxResults={max_results}: expected {expected_pages} page(s), took {pages}"
        );
    }
}

/// Every member a listed entry carries is the stored destination's, the same value the
/// single-resource reader serves — over both `ExpressionType` values, a description
/// present and omitted, and a destination whose expression was later updated.
#[tokio::test]
async fn a_listed_entry_reports_the_stored_destination() {
    let router = router();

    // (case, the create body, the PATCH to apply afterwards or None)
    let cases: Vec<(&str, Value, Option<Value>)> = vec![
        (
            "a rule target with a description",
            json!({
                "Name": "AlphaRule",
                "ExpressionType": "RuleName",
                "Expression": "alpha-rule",
                "Description": "the alpha rule",
                "RoleArn": ROLE,
            }),
            None,
        ),
        (
            "an MQTT topic with no description",
            json!({
                "Name": "BetaTopic",
                "ExpressionType": "MqttTopic",
                "Expression": "sim/uplink/beta",
                "RoleArn": ROLE,
            }),
            None,
        ),
        (
            "a destination re-pointed by an update",
            json!({
                "Name": "GammaUpdated",
                "ExpressionType": "RuleName",
                "Expression": "gamma-rule",
                "Description": "before",
                "RoleArn": ROLE,
            }),
            Some(json!({ "Expression": "sim/uplink/gamma", "ExpressionType": "MqttTopic" })),
        ),
    ];

    for (case, body, patch) in &cases {
        let name = body["Name"].as_str().expect("a Name").to_string();
        let (status, created) = create_destination(&router, body.clone()).await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "case {case:?}: expected 201, got {status} {created}"
        );
        if let Some(patch) = patch {
            let (status, patched) = call(
                &router,
                Method::PATCH,
                &format!("/destinations/{name}"),
                Some(patch.clone()),
            )
            .await;
            assert_eq!(
                status,
                StatusCode::NO_CONTENT,
                "case {case:?}: expected 204 from UpdateDestination, got {status} {patched}"
            );
        }
    }

    let (entries, _) = walk(&router, 0).await;
    for (case, body, patch) in &cases {
        let name = body["Name"].as_str().expect("a Name");
        let entry = entries
            .iter()
            .find(|entry| entry["Name"].as_str() == Some(name))
            .unwrap_or_else(|| panic!("case {case:?}: {name} is not in {entries:?}"));

        // The single-resource reader is the reference: the list projects the SAME stored
        // record, so every member the list shape carries must agree with it.
        let (status, fetched) =
            call(&router, Method::GET, &format!("/destinations/{name}"), None).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case {case:?}: expected 200 from GetDestination, got {status} {fetched}"
        );
        for member in ["Arn", "Name", "Expression", "ExpressionType", "RoleArn"] {
            assert_eq!(
                entry[member], fetched[member],
                "case {case:?}: {member} in the list is {:?}, GetDestination reports {:?}",
                entry[member], fetched[member]
            );
        }

        // A description the create omitted is reported by neither reader.
        let expected_description = patch
            .as_ref()
            .and_then(|patch| patch.get("Description").cloned())
            .or_else(|| body.get("Description").cloned())
            .unwrap_or(Value::Null);
        assert_eq!(
            entry["Description"], expected_description,
            "case {case:?}: expected Description {expected_description:?}, got {:?}",
            entry["Description"]
        );

        // The ARN is the one this service mints for the request's region.
        assert_eq!(
            entry["Arn"].as_str(),
            Some(format!("arn:aws:iotwireless:{REGION}:{ACCOUNT}:Destination/{name}").as_str()),
            "case {case:?}: unexpected Arn {:?}",
            entry["Arn"]
        );
    }
}

/// A deleted destination leaves the list, and every destination the delete did not name
/// stays — checked from the front, the middle and the back of the stored order.
#[tokio::test]
async fn a_deleted_destination_leaves_the_list() {
    let router = router();
    let mut remaining: Vec<String> = Vec::new();
    for index in 0..STORED {
        let name = format!("Removable{index}");
        seed(&router, &name).await;
        remaining.push(name);
    }
    remaining.sort();

    for where_from in ["middle", "front", "back"] {
        let position = match where_from {
            "middle" => remaining.len() / 2,
            "front" => 0,
            _ => remaining.len() - 1,
        };
        let name = remaining.remove(position);
        let (status, body) = call(
            &router,
            Method::DELETE,
            &format!("/destinations/{name}"),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "case {name}: expected 204 from the delete, got {status} {body}"
        );

        for max_results in [MAX_RESULTS_MIN, 1, 2] {
            let (entries, _) = walk(&router, max_results).await;
            assert_eq!(
                names(&entries),
                remaining,
                "case {where_from} {name} maxResults={max_results}: expected the surviving \
                 destinations, got {:?}",
                names(&entries)
            );
        }
    }
}

/// A `NextToken` this service did not issue is a 400, whatever it looks like; an empty
/// one is "no token", so the list is served from the start.
#[tokio::test]
async fn a_next_token_the_service_did_not_issue_is_refused() {
    let router = router();
    seed(&router, "TokenCase").await;

    for bad in ["deadbeef", "not-hex", &hex::encode("TokenCase"), "00"] {
        let (status, body) = call(
            &router,
            Method::GET,
            &format!("/destinations?nextToken={bad}"),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "case nextToken={bad:?}: expected 400, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case nextToken={bad:?}: expected ValidationException, got {body}"
        );
    }

    let (status, body) = call(&router, Method::GET, "/destinations?nextToken=", None).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "an empty nextToken must be served, got {status} {body}"
    );
    assert_eq!(
        body["DestinationList"]
            .as_array()
            .map(|list| list.len())
            .unwrap_or_default(),
        1,
        "an empty nextToken must list from the start, got {body}"
    );
}
