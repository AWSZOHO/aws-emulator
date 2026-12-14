// SPDX-License-Identifier: CC0-1.0

//! `ListDeviceProfiles`, end to end over HTTP.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch`
//! with a signed `http::Request` — so what is asserted is what an SDK client sees, not
//! a handler return value.
//!
//! The rules under test, each asserted over a SET of inputs rather than one recorded
//! request:
//!
//! * paging enumerates every stored profile exactly once, in one stable order, whatever
//!   the page size — and mints a `NextToken` only while a further page exists;
//! * `DeviceProfileType` narrows the list to the profiles of that type, for every value
//!   the modelled catalog names, and the entries it serves carry the identity the create
//!   minted and the reader reports;
//! * a delete is observable through this reader too, so a removed profile leaves the
//!   list — filtered or not — and every other one stays;
//! * a `NextToken` this service did not issue, and a `DeviceProfileType` outside the
//!   modelled catalog, are refused.

use http::{Method, StatusCode};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The ONE wire harness this crate's suites share.
use super::destination_and_wireless_device_lifecycle::{call, error_code, router};

/// `DeviceProfileType`'s modelled values — the model-generated constant, so the suite
/// and the service cannot drift apart.
const DEVICE_PROFILE_TYPES: &[&str] =
    service_com_amazonaws_iotwireless_iotwireless::ops::types::DEVICE_PROFILE_TYPE_VALUES;

/// `MaxResults`' published range on `ListDeviceProfiles`.
/// Source: `smithy_query(query="operation", operation="ListDeviceProfiles")`.
const MAX_RESULTS_MIN: i64 = 0;
const MAX_RESULTS_MAX: i64 = 250;

/// How many profiles of EACH modelled type the paging cases store.
const PER_TYPE: usize = 3;

async fn create_profile(router: &MultiServiceRouter, body: Value) -> (StatusCode, Value) {
    call(router, Method::POST, "/device-profiles", Some(body)).await
}

/// The create body for a profile of `profile_type`: the technology member names the
/// type, which is what the filter under test selects on.
fn body_of_type(profile_type: &str, name: &str) -> Value {
    let mut body = json!({ "Name": name });
    if profile_type == "Sidewalk" {
        body["Sidewalk"] = json!({});
    } else {
        body["LoRaWAN"] = json!({ "RfRegion": "EU868" });
    }
    body
}

/// Every `Id` the list serves, walked page by page at `max_results` (0 meaning "no
/// caller-supplied page size") under an optional `DeviceProfileType` filter, plus the
/// number of pages it took.
async fn walk(
    router: &MultiServiceRouter,
    max_results: i64,
    profile_type: Option<&str>,
    expected_total: usize,
) -> (Vec<String>, usize) {
    let case = format!("maxResults={max_results} type={profile_type:?}");
    let mut ids = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0;
    loop {
        let mut uri = format!("/device-profiles?maxResults={max_results}");
        if let Some(profile_type) = profile_type {
            uri.push_str(&format!("&deviceProfileType={profile_type}"));
        }
        if let Some(token) = &token {
            uri.push_str(&format!("&nextToken={token}"));
        }
        let (status, body) = call(router, Method::GET, &uri, None).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case {case}: expected 200, got {status} {body}"
        );
        pages += 1;
        let page = body["DeviceProfileList"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: no list in {body}"))
            .clone();
        if max_results > 0 {
            assert!(
                page.len() <= max_results as usize,
                "case {case}: a page returned {} entries",
                page.len()
            );
        }
        for entry in &page {
            let id = entry["Id"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: no Id in {entry}"))
                .to_string();
            // A listed entry carries the identity members the list's own shape models,
            // projected from the record the create persisted.
            assert!(
                entry["Arn"]
                    .as_str()
                    .is_some_and(|arn| arn.ends_with(&format!("DeviceProfile/{id}"))),
                "case {case}: expected an Arn ending in DeviceProfile/{id}, got {:?}",
                entry["Arn"]
            );
            assert!(
                entry["Name"].as_str().is_some(),
                "case {case}: expected the stored Name on {entry}"
            );
            ids.push(id);
        }
        token = body["NextToken"].as_str().map(str::to_string);
        if token.is_none() {
            return (ids, pages);
        }
        assert!(
            pages <= expected_total + 2,
            "case {case}: pagination did not terminate"
        );
    }
}

/// Create `PER_TYPE` profiles of every modelled type and return, per type, the ids in
/// the stable order the list walks them in, plus every id across all types.
async fn seed(router: &MultiServiceRouter) -> (Vec<(&'static str, Vec<String>)>, Vec<String>) {
    let mut by_type: Vec<(&'static str, Vec<String>)> = Vec::new();
    let mut all: Vec<String> = Vec::new();
    for profile_type in DEVICE_PROFILE_TYPES {
        let mut ids = Vec::new();
        for index in 0..PER_TYPE {
            let (status, body) = create_profile(
                router,
                body_of_type(profile_type, &format!("{profile_type}-Listed{index}")),
            )
            .await;
            assert_eq!(
                status,
                StatusCode::CREATED,
                "case {profile_type} {index}: expected 201, got {status} {body}"
            );
            let id = body["Id"]
                .as_str()
                .unwrap_or_else(|| panic!("case {profile_type} {index}: no Id in {body}"))
                .to_string();
            ids.push(id.clone());
            all.push(id);
        }
        // The list walks one stable id order, which is the order the store keys them in.
        ids.sort();
        by_type.push((profile_type, ids));
    }
    all.sort();
    (by_type, all)
}

/// Paging serves every stored profile exactly once, in the same order, at every page
/// size — including the published bounds of `MaxResults`.
#[tokio::test]
async fn paging_serves_every_device_profile_exactly_once() {
    let router = router();
    let (_, expected) = seed(&router).await;
    let stored = expected.len();

    for max_results in [
        MAX_RESULTS_MIN,
        1,
        2,
        stored as i64 - 1,
        stored as i64,
        stored as i64 + 1,
        MAX_RESULTS_MAX,
    ] {
        let (ids, pages) = walk(&router, max_results, None, stored).await;
        assert_eq!(
            ids, expected,
            "case maxResults={max_results}: expected every profile exactly once in id \
             order, got {ids:?}"
        );
        let expected_pages = if max_results == 0 {
            1
        } else {
            stored.div_ceil(max_results as usize)
        };
        assert_eq!(
            pages, expected_pages,
            "case maxResults={max_results}: expected {expected_pages} page(s), took {pages}"
        );
    }
}

/// `DeviceProfileType` lists the profiles of that type and no others, at every page
/// size, for every value the modelled catalog names.
#[tokio::test]
async fn the_type_filter_lists_only_the_profiles_of_that_type() {
    let router = router();
    let (by_type, all) = seed(&router).await;

    for (profile_type, expected) in &by_type {
        for max_results in [MAX_RESULTS_MIN, 1, 2, PER_TYPE as i64, MAX_RESULTS_MAX] {
            let (ids, _) = walk(&router, max_results, Some(profile_type), all.len()).await;
            assert_eq!(
                &ids, expected,
                "case {profile_type} maxResults={max_results}: expected only that type's \
                 profiles, got {ids:?}"
            );
        }
    }

    // Unfiltered, the same store serves the union of the per-type lists.
    let (ids, _) = walk(&router, MAX_RESULTS_MIN, None, all.len()).await;
    assert_eq!(
        ids, all,
        "an unfiltered list must serve every type's profiles, got {ids:?}"
    );
}

/// A deleted profile leaves the list — filtered and unfiltered — and every profile the
/// delete did not name stays.
#[tokio::test]
async fn a_deleted_profile_leaves_the_list() {
    let router = router();
    let (mut by_type, mut all) = seed(&router).await;

    // Delete from the middle, the front and the back of each type's list, so the
    // surviving order is re-checked around each removal point.
    for where_from in ["middle", "front", "back"] {
        for (profile_type, ids) in by_type.iter_mut() {
            let position = match where_from {
                "middle" => ids.len() / 2,
                "front" => 0,
                _ => ids.len() - 1,
            };
            let id = ids.remove(position);
            all.retain(|kept| kept != &id);
            let (status, body) = call(
                &router,
                Method::DELETE,
                &format!("/device-profiles/{id}"),
                None,
            )
            .await;
            assert_eq!(
                status,
                StatusCode::NO_CONTENT,
                "case {profile_type} {id}: expected 204 from the delete, got {status} {body}"
            );

            for max_results in [MAX_RESULTS_MIN, 1, 2] {
                let (served, _) =
                    walk(&router, max_results, Some(profile_type), all.len() + 1).await;
                assert_eq!(
                    &served, ids,
                    "case {where_from} {profile_type} {id} maxResults={max_results}: expected \
                     the surviving profiles of that type, got {served:?}"
                );
            }
        }

        let (served, _) = walk(&router, 1, None, all.len() + 1).await;
        assert_eq!(
            served, all,
            "case {where_from}: expected every surviving profile, got {served:?}"
        );
    }
}

/// A `NextToken` this service did not issue is a 400, whatever it looks like; an EMPTY
/// one is "no token" and serves the list from the start.
#[tokio::test]
async fn a_next_token_the_service_did_not_issue_is_refused() {
    let router = router();
    let (_, created) = create_profile(&router, json!({ "LoRaWAN": {} })).await;
    let id = created["Id"].as_str().expect("an Id").to_string();

    for bad in ["deadbeef", "not-hex", &hex::encode(&id), "00"] {
        let (status, body) = call(
            &router,
            Method::GET,
            &format!("/device-profiles?nextToken={bad}"),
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

    let (status, body) = call(&router, Method::GET, "/device-profiles?nextToken=", None).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "an empty nextToken must be served, got {status} {body}"
    );
    assert_eq!(
        body["DeviceProfileList"]
            .as_array()
            .map(|list| list.len())
            .unwrap_or_default(),
        1,
        "an empty nextToken must list from the start, got {body}"
    );
}

/// A `DeviceProfileType` outside the modelled catalog is refused, while every value in
/// it is served.
#[tokio::test]
async fn a_device_profile_type_outside_the_catalog_is_refused() {
    let router = router();
    create_profile(&router, json!({ "Name": "Typed", "LoRaWAN": {} })).await;

    for bad in ["lorawan", "LORAWAN", "Zigbee", "LoRaWAN.", ""] {
        let (status, body) = call(
            &router,
            Method::GET,
            &format!("/device-profiles?deviceProfileType={bad}"),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "case deviceProfileType={bad:?}: expected 400, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case deviceProfileType={bad:?}: expected ValidationException, got {body}"
        );
    }

    for profile_type in DEVICE_PROFILE_TYPES {
        let (status, body) = call(
            &router,
            Method::GET,
            &format!("/device-profiles?deviceProfileType={profile_type}"),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case deviceProfileType={profile_type:?}: expected 200, got {status} {body}"
        );
    }
}
