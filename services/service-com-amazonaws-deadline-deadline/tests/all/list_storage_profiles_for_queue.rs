// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListStorageProfilesForQueue`.
//!
//! The rules under test:
//!
//! * the list reports the storage profiles of the queue's own farm that the queue still
//!   names in its `allowedStorageProfileIds` — the same set `GetStorageProfileForQueue`
//!   resolves a single profile out of — each summary carrying the profile's stored
//!   identity, oldest profile first;
//! * paging hands back every allowed profile exactly once in at most `maxResults` per page
//!   and stops handing back a token at the end; an unknown token and a `maxResults` outside
//!   its modeled range are each a 400 `ValidationException`;
//! * the list hangs off the queue's path, so a farm or a queue this emulator does not hold
//!   is a 404 `ResourceNotFoundException` naming the missing level;
//! * the list follows the stored allowed list, so an `UpdateQueue` that adds or removes an
//!   id moves the profile into or out of it, and listing writes nothing.
//!
//! The harness (`Emulator`) is the one `farm_queue_job` already drives the service with, so
//! these tests go through routing, deserialization, constraint validation, the handler and
//! serialization, exactly as the router does in production.

use serde_json::{json, Value};

use crate::farm_queue_job::{absent_id, error_code, string_at, Emulator};

/// Modeled `@range` bounds of `MaxResults`, the target of `maxResults` (`range 1..100`,
/// default 100), from
/// `smithy_query(query="operation", operation="ListStorageProfilesForQueue")`.
const MIN_MAX_RESULTS: i64 = 1;
const MAX_MAX_RESULTS: i64 = 100;

/// Every value of the modeled `StorageProfileOperatingSystemFamily`, from
/// `smithy_query(query="shape", shape="StorageProfileOperatingSystemFamily")`: `WINDOWS`,
/// `LINUX`, `MACOS`.
const OS_FAMILIES: [&str; 3] = ["WINDOWS", "LINUX", "MACOS"];

/// Collection path of the queue's storage profiles, from
/// `smithy_query(query="operation", operation="ListStorageProfilesForQueue")`:
/// `GET /2023-10-12/farms/{farmId}/queues/{queueId}/storage-profiles`.
fn queue_profiles_path(farm_id: &str, queue_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/storage-profiles")
}

/// Single-profile path under the same queue, from
/// `smithy_query(query="operation", operation="GetStorageProfileForQueue")`.
fn queue_profile_path(farm_id: &str, queue_id: &str, storage_profile_id: &str) -> String {
    format!("{}/{storage_profile_id}", queue_profiles_path(farm_id, queue_id))
}

/// Create a storage profile under `farm_id` from `request` and return its id.
async fn create_profile(emulator: &Emulator, farm_id: &str, request: Value) -> String {
    let (status, body) = emulator
        .post(
            &format!("/2023-10-12/farms/{farm_id}/storage-profiles"),
            request,
        )
        .await;
    assert_eq!(
        status, 200,
        "CreateStorageProfile: expected 200, got {status} with {body}"
    );
    string_at(&body, "storageProfileId")
}

/// Create a queue under `farm_id` allowing `allowed` (the member is left out entirely when
/// `allowed` is `None`) and return its id.
async fn create_queue(
    emulator: &Emulator,
    farm_id: &str,
    display_name: &str,
    allowed: Option<&[&str]>,
) -> String {
    let mut request = json!({"displayName": display_name});
    if let Some(allowed) = allowed {
        request["allowedStorageProfileIds"] = json!(allowed);
    }
    let (status, body) = emulator
        .post(&format!("/2023-10-12/farms/{farm_id}/queues"), request)
        .await;
    assert_eq!(
        status, 200,
        "CreateQueue {display_name}: expected 200, got {status} with {body}"
    );
    string_at(&body, "queueId")
}

/// The `storageProfiles` array of a successful answer.
fn profiles_of(case: &str, body: &Value) -> Vec<Value> {
    body["storageProfiles"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a storageProfiles list in {body}"))
        .clone()
}

/// The ids of the `storageProfiles` array, in the order the answer holds them.
fn listed_ids(case: &str, body: &Value) -> Vec<String> {
    profiles_of(case, body)
        .iter()
        .map(|item| string_at(item, "storageProfileId"))
        .collect()
}

/// Every member a `StorageProfileSummary` carries, from
/// `smithy_query(query="shape", shape="StorageProfileSummary")` — all three are required —
/// as a comparable value.
fn summary_members(item: &Value) -> Vec<(&'static str, Value)> {
    ["storageProfileId", "displayName", "osFamily"]
        .into_iter()
        .map(|member| (member, item.get(member).cloned().unwrap_or(Value::Null)))
        .collect()
}

/// One row of the allowed-list table below: the case name, the ids the queue allows (`None`
/// for a queue created without the member at all), and the indices into the farm's held
/// profiles the list is then expected to report, in order.
type AllowedCase<'a> = (&'a str, Option<Vec<&'a str>>, Vec<usize>);

/// Walk every page for one queue at `max_results` and return the ids in the order they were
/// handed back.
async fn page_all(
    emulator: &Emulator,
    case: &str,
    farm_id: &str,
    queue_id: &str,
    max_results: i64,
) -> Vec<String> {
    let mut seen = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let query = match &token {
            Some(token) => format!("?maxResults={max_results}&nextToken={token}"),
            None => format!("?maxResults={max_results}"),
        };
        let (status, body) = emulator
            .get(&format!(
                "{}{query}",
                queue_profiles_path(farm_id, queue_id)
            ))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListStorageProfilesForQueue to answer 200, got {status} \
             with {body}"
        );
        let page = profiles_of(case, &body);
        assert!(
            page.len() as i64 <= max_results,
            "case {case:?}: expected at most {max_results} profiles on a page, got {}",
            page.len()
        );
        seen.extend(page.iter().map(|item| string_at(item, "storageProfileId")));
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
async fn a_queue_lists_exactly_the_profiles_it_allows() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Listing farm").await;
    let other_farm_id = emulator.farm("Other farm").await;

    // Three profiles of the farm, created oldest first, spanning every modeled OS family
    // and both a profile with locations and one without.
    let creates = [
        json!({
            "displayName": "Windows storage",
            "osFamily": OS_FAMILIES[0],
            "fileSystemLocations": [{"name": "Assets", "path": "/mnt/assets", "type": "SHARED"}],
        }),
        json!({"displayName": "Linux storage", "osFamily": OS_FAMILIES[1]}),
        json!({
            "displayName": "macOS storage",
            "osFamily": OS_FAMILIES[2],
            "fileSystemLocations": [],
        }),
    ];
    let mut held: Vec<String> = Vec::new();
    for create in &creates {
        held.push(create_profile(&emulator, &farm_id, create.clone()).await);
    }
    let other_profile_id = create_profile(
        &emulator,
        &other_farm_id,
        json!({"displayName": "Elsewhere", "osFamily": OS_FAMILIES[1]}),
    )
    .await;
    let absent_profile = absent_id("sp", "00000000000000000000000000000009");

    // The rule: the list is the farm's profiles the queue still allows, oldest first. The
    // rows differ along what the queue allows — nothing at all, an empty list, one id,
    // several given in the reverse of the order the farm created them, an id no profile of
    // the farm answers to, an id of another farm's profile, and every one it holds.
    let cases: Vec<AllowedCase> = vec![
        ("no allowedStorageProfileIds member at all", None, vec![]),
        ("an empty allowed list", Some(vec![]), vec![]),
        ("one allowed profile", Some(vec![&held[1]]), vec![1]),
        (
            "two allowed ids in the reverse of the order the farm created them",
            Some(vec![&held[2], &held[0]]),
            vec![0, 2],
        ),
        (
            "an allowed id the farm holds no profile for",
            Some(vec![&absent_profile]),
            vec![],
        ),
        (
            "an allowed id of another farm's profile",
            Some(vec![&other_profile_id]),
            vec![],
        ),
        (
            "every profile of the farm beside an id it does not hold",
            Some(vec![&held[0], &absent_profile, &held[1], &held[2]]),
            vec![0, 1, 2],
        ),
    ];

    for (case, allowed, expected) in &cases {
        let queue_id = create_queue(&emulator, &farm_id, case, allowed.as_deref()).await;
        let (status, body) = emulator
            .get(&queue_profiles_path(&farm_id, &queue_id))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListStorageProfilesForQueue to answer 200, got {status} \
             with {body}"
        );
        let want: Vec<String> = expected.iter().map(|index| held[*index].clone()).collect();
        assert_eq!(
            listed_ids(case, &body),
            want,
            "case {case:?}: expected the allowed profiles oldest first, got {body}"
        );
        assert!(
            body.get("nextToken").is_none(),
            "case {case:?}: expected no nextToken on a complete page, got {body}"
        );

        // Each summary carries the profile's stored identity, which is the identity the
        // single-profile read through the same queue reports.
        for (item, index) in profiles_of(case, &body).iter().zip(expected.iter()) {
            assert_eq!(
                (
                    string_at(item, "storageProfileId"),
                    string_at(item, "displayName"),
                    string_at(item, "osFamily"),
                ),
                (
                    held[*index].clone(),
                    string_at(&creates[*index], "displayName"),
                    string_at(&creates[*index], "osFamily"),
                ),
                "case {case:?}: expected the stored identity on the summary, got {item}"
            );
            let (status, got) = emulator
                .get(&queue_profile_path(&farm_id, &queue_id, &held[*index]))
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected GetStorageProfileForQueue to answer 200, got {status} \
                 with {got}"
            );
            assert_eq!(
                summary_members(item),
                summary_members(&got),
                "case {case:?}: expected the summary to agree with GetStorageProfileForQueue, \
                 got {item} against {got}"
            );
        }

        // A read does not change what the next reader sees.
        let (_, again) = emulator
            .get(&queue_profiles_path(&farm_id, &queue_id))
            .await;
        assert_eq!(
            again, body,
            "case {case:?}: a second list answered differently, got {again}"
        );
    }
}

#[tokio::test]
async fn paging_hands_back_every_allowed_profile_exactly_once() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Paging farm").await;

    let mut held: Vec<String> = Vec::new();
    for index in 0..7 {
        held.push(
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
    let allowed: Vec<&str> = held.iter().map(String::as_str).collect();
    let queue_id = create_queue(&emulator, &farm_id, "Paging queue", Some(&allowed)).await;

    // The order every page size walks: the order the unpaged list reports.
    let (_, listed) = emulator
        .get(&queue_profiles_path(&farm_id, &queue_id))
        .await;
    let default_order = listed_ids("default page", &listed);
    assert_eq!(
        default_order, held,
        "expected the unpaged list to report every allowed profile oldest first, got {listed}"
    );

    // The rule: paging returns every allowed profile exactly once, at most `maxResults` per
    // page, in one stable order. The rows are page sizes that divide the set evenly,
    // unevenly and exceed it, plus both published bounds of `maxResults`.
    for max_results in [MIN_MAX_RESULTS, 2, 3, 7, 50, MAX_MAX_RESULTS] {
        let case = format!("maxResults {max_results}");
        let seen = page_all(&emulator, &case, &farm_id, &queue_id, max_results).await;
        assert_eq!(
            seen, default_order,
            "case {case:?}: expected every allowed profile exactly once in the unpaged order \
             {default_order:?}, got {seen:?}"
        );
    }
}

#[tokio::test]
async fn a_max_results_or_token_outside_the_contract_is_refused() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Bounded paging farm").await;
    let storage_profile_id = create_profile(
        &emulator,
        &farm_id,
        json!({"displayName": "Bounded", "osFamily": OS_FAMILIES[1]}),
    )
    .await;
    let queue_id = create_queue(
        &emulator,
        &farm_id,
        "Bounded queue",
        Some(&[storage_profile_id.as_str()]),
    )
    .await;

    // The rule: `maxResults` stays inside its modeled range and a token names a place in
    // this list, so a value outside the range and a token that names nothing are each a 400
    // ValidationException rather than a page. The values AT the published bounds are walked
    // by the paging table above.
    let cases: Vec<(&str, String)> = vec![
        (
            "one below the modeled minimum",
            format!("?maxResults={}", MIN_MAX_RESULTS - 1),
        ),
        (
            "one above the modeled maximum",
            format!("?maxResults={}", MAX_MAX_RESULTS + 1),
        ),
        (
            "a token no profile of this list answers to",
            format!(
                "?nextToken={}",
                absent_id("sp", "00000000000000000000000000000009")
            ),
        ),
    ];
    for (case, query) in &cases {
        let (status, body) = emulator
            .get(&format!("{}{query}", queue_profiles_path(&farm_id, &queue_id)))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected ListStorageProfilesForQueue to answer 400, got {status} \
             with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {body}"
        );
    }
}

#[tokio::test]
async fn the_list_is_reached_only_through_a_held_farm_and_queue() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Owning farm").await;
    let other_farm_id = emulator.farm("Other farm").await;
    let storage_profile_id = create_profile(
        &emulator,
        &farm_id,
        json!({"displayName": "Owned", "osFamily": OS_FAMILIES[0]}),
    )
    .await;
    let queue_id = create_queue(
        &emulator,
        &farm_id,
        "Owning queue",
        Some(&[storage_profile_id.as_str()]),
    )
    .await;
    let other_queue_id = create_queue(&emulator, &other_farm_id, "Other queue", Some(&[])).await;
    let absent_farm = absent_id("farm", "00000000000000000000000000000001");
    let absent_queue = absent_id("queue", "00000000000000000000000000000002");

    // The rule: the list hangs off the queue's path, so each level is resolved in the order
    // the path nests them and a level that is missing is a 404 naming it.
    let cases: Vec<(&str, &str, &str, &str, &str)> = vec![
        (
            "an unheld farm",
            &absent_farm,
            &queue_id,
            "farm",
            &absent_farm,
        ),
        (
            "an unheld queue under a held farm",
            &farm_id,
            &absent_queue,
            "queue",
            &absent_queue,
        ),
        (
            "a queue of another farm",
            &farm_id,
            &other_queue_id,
            "queue",
            &other_queue_id,
        ),
    ];
    for (case, farm, queue, resource_type, resource_id) in &cases {
        let (status, body) = emulator.get(&queue_profiles_path(farm, queue)).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected ListStorageProfilesForQueue to answer 404, got {status} \
             with {body}"
        );
        assert_eq!(
            (
                error_code(&body),
                string_at(&body, "resourceType"),
                string_at(&body, "resourceId"),
                string_at(&body, "message"),
            ),
            (
                "ResourceNotFoundException".to_string(),
                (*resource_type).to_string(),
                (*resource_id).to_string(),
                format!("Resource of type {resource_type} with id {resource_id} does not exist."),
            ),
            "case {case:?}: expected the 404 to name the missing level, got {body}"
        );
    }

    // The queue that does hold the allowance still serves its list, so the refusals above
    // are about what each request named.
    let (status, body) = emulator
        .get(&queue_profiles_path(&farm_id, &queue_id))
        .await;
    assert_eq!(
        status, 200,
        "the owning queue: expected 200, got {status} with {body}"
    );
    assert_eq!(
        listed_ids("the owning queue", &body),
        vec![storage_profile_id],
        "the owning queue: expected its allowed profile, got {body}"
    );
}

#[tokio::test]
async fn the_list_follows_the_queue_s_stored_allowed_list() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Patching farm").await;
    let mut held: Vec<String> = Vec::new();
    for (index, os_family) in OS_FAMILIES.iter().enumerate() {
        held.push(
            create_profile(
                &emulator,
                &farm_id,
                json!({"displayName": format!("patched-{index}"), "osFamily": os_family}),
            )
            .await,
        );
    }
    let queue_id = create_queue(
        &emulator,
        &farm_id,
        "Patched queue",
        Some(&[held[0].as_str()]),
    )
    .await;

    // The rule applied over a changing allowed list: what the queue allows at the moment of
    // the call is what the call reports. The rows are the patches `UpdateQueue` accepts —
    // an add, a wider add, a remove, and an add and a remove together.
    let cases: Vec<(&str, Value, Vec<usize>)> = vec![
        (
            "adding one id",
            json!({"allowedStorageProfileIdsToAdd": [held[1]]}),
            vec![0, 1],
        ),
        (
            "adding the last id",
            json!({"allowedStorageProfileIdsToAdd": [held[2]]}),
            vec![0, 1, 2],
        ),
        (
            "removing the oldest id",
            json!({"allowedStorageProfileIdsToRemove": [held[0]]}),
            vec![1, 2],
        ),
        (
            "adding one and removing another at once",
            json!({
                "allowedStorageProfileIdsToAdd": [held[0]],
                "allowedStorageProfileIdsToRemove": [held[2]],
            }),
            vec![0, 1],
        ),
        (
            "removing everything that is left",
            json!({"allowedStorageProfileIdsToRemove": [held[0], held[1]]}),
            vec![],
        ),
    ];

    for (case, patch, expected) in &cases {
        let (status, body) = emulator
            .call(
                "PATCH",
                &format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}"),
                Some(patch.clone()),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateQueue to answer 200, got {status} with {body}"
        );
        let (status, body) = emulator
            .get(&queue_profiles_path(&farm_id, &queue_id))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListStorageProfilesForQueue to answer 200, got {status} \
             with {body}"
        );
        let want: Vec<String> = expected.iter().map(|index| held[*index].clone()).collect();
        assert_eq!(
            listed_ids(case, &body),
            want,
            "case {case:?}: expected the patched allowed list, got {body}"
        );
    }
}
