// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListStorageProfiles`.
//!
//! The rules under test:
//!
//! * `ListStorageProfiles` reports the storage profiles of the farm in its path and nothing
//!   else, each summary carrying the stored identity `GetStorageProfile` reports for the
//!   same profile (`storageProfileId`, `displayName`, `osFamily`) and no other member;
//! * paging hands back every profile exactly once in at most `maxResults` per page, in one
//!   stable order, and stops handing back a token at the end; an unknown token and a
//!   `maxResults` outside its modeled range are each a 400 `ValidationException`;
//! * a storage profile hangs off its farm, so listing under a farm this emulator does not
//!   hold is a 404 `ResourceNotFoundException` naming the farm, and a farm holding no
//!   profiles lists none;
//! * the list follows stored state, so a create adds a profile to it and a delete removes
//!   it, while listing itself writes nothing.
//!
//! The harness (`Emulator`) is the one `farm_queue_job` already drives the service with, so
//! these tests go through routing, deserialization, constraint validation, the handler and
//! serialization, exactly as the router does in production.

use serde_json::{json, Value};

use crate::farm_queue_job::{absent_id, error_code, is_resource_id, string_at, Emulator};

/// Modeled `@range` bounds of `MaxResults`, the target of `maxResults` (`range 1..100`,
/// default 100), from `smithy_query(query="operation", operation="ListStorageProfiles")`.
const MIN_MAX_RESULTS: i64 = 1;
const MAX_MAX_RESULTS: i64 = 100;

/// Every value of the modeled `StorageProfileOperatingSystemFamily`, from
/// `smithy_query(query="shape", shape="StorageProfileOperatingSystemFamily")`: `WINDOWS`,
/// `LINUX`, `MACOS`.
const OS_FAMILIES: [&str; 3] = ["WINDOWS", "LINUX", "MACOS"];

/// Modeled `@length` bounds of `ResourceName`, the target of `displayName` (`len 1..100`),
/// from `smithy_query(query="operation", operation="CreateStorageProfile")`.
const MIN_DISPLAY_NAME: usize = 1;
const MAX_DISPLAY_NAME: usize = 100;

/// Every member a `StorageProfileSummary` carries, from
/// `smithy_query(query="shape", shape="StorageProfileSummary")`: all three are required.
const SUMMARY_MEMBERS: [&str; 3] = ["storageProfileId", "displayName", "osFamily"];

/// Collection path of the storage-profile resource, from
/// `smithy_query(query="operation", operation="ListStorageProfiles")`:
/// `GET /2023-10-12/farms/{farmId}/storage-profiles`.
fn profiles_path(farm_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/storage-profiles")
}

/// Single-profile path, from `smithy_query(query="operation", operation="GetStorageProfile")`.
fn profile_path(farm_id: &str, storage_profile_id: &str) -> String {
    format!("{}/{storage_profile_id}", profiles_path(farm_id))
}

/// Create a storage profile under `farm_id` from `request` and return its id.
async fn create_profile(emulator: &Emulator, farm_id: &str, request: Value) -> String {
    let (status, body) = emulator.post(&profiles_path(farm_id), request).await;
    assert_eq!(
        status, 200,
        "CreateStorageProfile: expected 200, got {status} with {body}"
    );
    string_at(&body, "storageProfileId")
}

/// The `storageProfiles` array of a successful `ListStorageProfiles` answer.
fn profiles_of(case: &str, body: &Value) -> Vec<Value> {
    body["storageProfiles"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a storageProfiles list in {body}"))
        .clone()
}

/// The ids a single `ListStorageProfiles` page reports, in the order it reports them.
fn ids_of(case: &str, body: &Value) -> Vec<String> {
    profiles_of(case, body)
        .iter()
        .map(|item| string_at(item, "storageProfileId"))
        .collect()
}

/// Walk every page of `ListStorageProfiles` for `farm_id` at `max_results` and return the
/// ids in the order they were handed back.
async fn page_all(emulator: &Emulator, case: &str, farm_id: &str, max_results: i64) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let query = match &token {
            Some(token) => format!("?maxResults={max_results}&nextToken={token}"),
            None => format!("?maxResults={max_results}"),
        };
        let (status, body) = emulator
            .get(&format!("{}{query}", profiles_path(farm_id)))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListStorageProfiles to answer 200, got {status} with {body}"
        );
        let page = ids_of(case, &body);
        assert!(
            page.len() as i64 <= max_results,
            "case {case:?}: expected at most {max_results} profiles on a page, got {}",
            page.len()
        );
        seen.extend(page);
        pages += 1;
        assert!(
            pages <= seen.len() + 2,
            "case {case:?}: paging did not terminate after {pages} pages"
        );
        match body.get("nextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    seen
}

#[tokio::test]
async fn list_storage_profiles_reports_the_stored_identity_of_each_profile() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Listing farm").await;

    // The rule: each summary carries the stored identity of the farm's profile. The rows
    // differ along the members a create accepts — every operating-system family the model
    // names, the display name at both published length bounds, and a location list that is
    // absent, empty and populated (locations are not a summary member, so a profile that
    // has them still lists the same three).
    let cases: Vec<(&str, Value)> = vec![
        (
            "no fileSystemLocations member at all",
            json!({"displayName": "Windows renders", "osFamily": OS_FAMILIES[0]}),
        ),
        (
            "an empty location list",
            json!({
                "displayName": "Linux renders",
                "osFamily": OS_FAMILIES[1],
                "fileSystemLocations": [],
            }),
        ),
        (
            "a populated location list",
            json!({
                "displayName": "macOS renders",
                "osFamily": OS_FAMILIES[2],
                "fileSystemLocations": [
                    {"name": "Assets", "path": "/mnt/assets", "type": "SHARED"},
                    {"name": "Scratch", "path": "/local/scratch", "type": "LOCAL"},
                ],
            }),
        ),
        (
            "a display name at the modeled minimum length",
            json!({
                "displayName": "A".repeat(MIN_DISPLAY_NAME),
                "osFamily": OS_FAMILIES[2],
            }),
        ),
        (
            "a display name at the modeled maximum length",
            json!({
                "displayName": "Z".repeat(MAX_DISPLAY_NAME),
                "osFamily": OS_FAMILIES[1],
            }),
        ),
    ];

    let mut created: Vec<(&str, String)> = Vec::new();
    for (case, request) in &cases {
        created.push((
            case,
            create_profile(&emulator, &farm_id, request.clone()).await,
        ));
    }

    let (status, listed) = emulator.get(&profiles_path(&farm_id)).await;
    assert_eq!(
        status, 200,
        "expected ListStorageProfiles to answer 200, got {status} with {listed}"
    );
    let items = profiles_of("every stored profile", &listed);
    assert_eq!(
        items.len(),
        created.len(),
        "expected every created profile on the default page, got {listed}"
    );
    assert!(
        listed.get("nextToken").is_none(),
        "expected no nextToken once the list is exhausted, got {listed}"
    );

    for ((case, storage_profile_id), request) in
        created.iter().zip(cases.iter().map(|(_, body)| body))
    {
        let item = items
            .iter()
            .find(|item| string_at(item, "storageProfileId") == *storage_profile_id)
            .unwrap_or_else(|| panic!("case {case:?}: expected {storage_profile_id} in {listed}"));
        assert!(
            is_resource_id(storage_profile_id, "sp"),
            "case {case:?}: expected a ^sp-[0-9a-f]{{32}}$ id, got {storage_profile_id:?}"
        );
        assert_eq!(
            (
                string_at(item, "displayName"),
                string_at(item, "osFamily"),
            ),
            (
                string_at(request, "displayName"),
                string_at(request, "osFamily"),
            ),
            "case {case:?}: expected the stored identity on the summary, got {item}"
        );
        // A summary carries exactly the members the model declares for it, so the profile's
        // other stored values (locations, stamps) stay with the single-profile read.
        let mut members: Vec<String> = item
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: expected a summary object, got {item}"))
            .keys()
            .cloned()
            .collect();
        members.sort();
        let mut want: Vec<String> = SUMMARY_MEMBERS.iter().map(|m| (*m).to_string()).collect();
        want.sort();
        assert_eq!(
            members, want,
            "case {case:?}: expected exactly the modeled summary members, got {item}"
        );

        // The summary is the stored profile, so every member it shares with
        // `GetStorageProfile` agrees.
        let (status, got) = emulator
            .get(&profile_path(&farm_id, storage_profile_id))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetStorageProfile to answer 200, got {status} with {got}"
        );
        for member in SUMMARY_MEMBERS {
            assert_eq!(
                item.get(member),
                got.get(member),
                "case {case:?}: expected {member} to agree with GetStorageProfile, got {item} \
                 against {got}"
            );
        }
    }

    // A read does not change what the next reader sees.
    let (_, again) = emulator.get(&profiles_path(&farm_id)).await;
    assert_eq!(
        again, listed,
        "a second ListStorageProfiles answered differently, got {again}"
    );
}

#[tokio::test]
async fn list_storage_profiles_pages_over_every_profile_exactly_once() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Paging farm").await;

    let mut created: Vec<String> = Vec::new();
    for index in 0..7 {
        created.push(
            create_profile(
                &emulator,
                &farm_id,
                json!({
                    "displayName": format!("page-{index}"),
                    "osFamily": OS_FAMILIES[index % OS_FAMILIES.len()],
                }),
            )
            .await,
        );
    }
    let mut want = created.clone();
    want.sort();

    // The rule: paging returns every profile exactly once, in at most `maxResults` per
    // page, and stops handing back a token at the end. The rows are page sizes that divide
    // the set evenly, unevenly and exceed it, plus both published bounds of `maxResults`.
    for max_results in [MIN_MAX_RESULTS, 2, 3, 7, 50, MAX_MAX_RESULTS] {
        let case = format!("maxResults {max_results}");
        let seen = page_all(&emulator, &case, &farm_id, max_results).await;
        let mut sorted = seen.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(
            sorted, want,
            "case {case:?}: expected every profile exactly once, got {seen:?}"
        );
        // Paging order is stable, so the same walk at the same page size repeats itself.
        let again = page_all(&emulator, &case, &farm_id, max_results).await;
        assert_eq!(
            again, seen,
            "case {case:?}: expected a stable paging order, got {again:?} after {seen:?}"
        );
    }

    // Every page size walks the set in one order: the order the default page reports.
    let (_, listed) = emulator.get(&profiles_path(&farm_id)).await;
    let default_order = ids_of("default page", &listed);
    for max_results in [MIN_MAX_RESULTS, 3, MAX_MAX_RESULTS] {
        let case = format!("order at maxResults {max_results}");
        let seen = page_all(&emulator, &case, &farm_id, max_results).await;
        assert_eq!(
            seen, default_order,
            "case {case:?}: expected the same order as the unpaged list {default_order:?}, got \
             {seen:?}"
        );
    }
}

#[tokio::test]
async fn a_max_results_outside_the_modeled_range_or_an_unissued_token_is_refused() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Bounded paging farm").await;
    create_profile(
        &emulator,
        &farm_id,
        json!({"displayName": "Bounded", "osFamily": OS_FAMILIES[0]}),
    )
    .await;

    // The rule: `maxResults` stays inside its modeled range, so a value outside it is a 400
    // ValidationException rather than a page. The values AT the published bounds are walked
    // by the paging table above.
    let cases: Vec<(&str, i64)> = vec![
        ("one below the modeled minimum", MIN_MAX_RESULTS - 1),
        ("one above the modeled maximum", MAX_MAX_RESULTS + 1),
    ];
    for (case, max_results) in &cases {
        let (status, body) = emulator
            .get(&format!(
                "{}?maxResults={max_results}",
                profiles_path(&farm_id)
            ))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected ListStorageProfiles to answer 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {body}"
        );
    }

    // A token this emulator never issued is a client error, not an empty page.
    let unknown = absent_id("sp", "00000000000000000000000000000009");
    let (status, body) = emulator
        .get(&format!("{}?nextToken={unknown}", profiles_path(&farm_id)))
        .await;
    assert_eq!(
        status, 400,
        "unknown nextToken: expected 400, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "unknown nextToken: expected a ValidationException, got {body}"
    );
}

#[tokio::test]
async fn list_storage_profiles_reports_only_the_profiles_of_its_own_farm() {
    let emulator = Emulator::new();
    let left = emulator.farm("Left farm").await;
    let right = emulator.farm("Right farm").await;
    let empty = emulator.farm("Empty farm").await;

    let mut left_profiles = vec![
        create_profile(
            &emulator,
            &left,
            json!({"displayName": "left-one", "osFamily": OS_FAMILIES[0]}),
        )
        .await,
        create_profile(
            &emulator,
            &left,
            json!({"displayName": "left-two", "osFamily": OS_FAMILIES[1]}),
        )
        .await,
    ];
    left_profiles.sort();
    let right_profiles = vec![
        create_profile(
            &emulator,
            &right,
            json!({"displayName": "right-one", "osFamily": OS_FAMILIES[2]}),
        )
        .await,
    ];

    // The rule: a storage profile hangs off its farm, so a list reports that farm's
    // profiles and no other farm's — a farm holding none lists none.
    let cases: Vec<(&str, &String, Vec<String>)> = vec![
        ("the farm holding two profiles", &left, left_profiles.clone()),
        ("the farm holding one profile", &right, right_profiles),
        ("a farm holding no profiles", &empty, Vec::new()),
    ];
    for (case, farm_id, expected) in &cases {
        let (status, body) = emulator.get(&profiles_path(farm_id)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListStorageProfiles to answer 200, got {status} with {body}"
        );
        let mut listed = ids_of(case, &body);
        listed.sort();
        let mut want = expected.clone();
        want.sort();
        assert_eq!(
            listed, want,
            "case {case:?}: expected exactly this farm's profiles {want:?}, got {listed:?}"
        );
        assert!(
            body.get("nextToken").is_none(),
            "case {case:?}: expected no nextToken on a complete page, got {body}"
        );
    }

    // The list follows stored state: a delete takes its profile out of it and leaves the
    // rest.
    let (status, body) = emulator
        .call("DELETE", &profile_path(&left, &left_profiles[0]), None, None)
        .await;
    assert_eq!(
        status, 200,
        "DeleteStorageProfile: expected 200, got {status} with {body}"
    );
    let (_, after) = emulator.get(&profiles_path(&left)).await;
    assert_eq!(
        ids_of("after a delete", &after),
        vec![left_profiles[1].clone()],
        "expected the deleted profile to leave the list, got {after}"
    );

    // A list under a farm this emulator does not hold names the farm in a 404.
    let absent_farm = absent_id("farm", "00000000000000000000000000000001");
    let (status, body) = emulator.get(&profiles_path(&absent_farm)).await;
    assert_eq!(
        status, 404,
        "an unheld farm: expected ListStorageProfiles to answer 404, got {status} with {body}"
    );
    assert_eq!(
        (
            error_code(&body),
            string_at(&body, "resourceType"),
            string_at(&body, "resourceId"),
        ),
        (
            "ResourceNotFoundException".to_string(),
            "farm".to_string(),
            absent_farm,
        ),
        "an unheld farm: expected the 404 to name the farm, got {body}"
    );
}
