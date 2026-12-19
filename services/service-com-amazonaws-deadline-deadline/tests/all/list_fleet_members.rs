// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListFleetMembers`.
//!
//! The rules under test:
//!
//! * a fleet's members are the state the fleet holds, so the list reports exactly the
//!   memberships stored under the fleet in its path — every modelled member of each one, and
//!   no other fleet's;
//! * the order is the order of the members' own principal ids, the same on every call, so a
//!   page token names one place in the list;
//! * paging hands back every member exactly once in at most `maxResults` per page and stops
//!   handing back a token at the end; an unknown token, and a `maxResults` outside the
//!   modelled range, are both a 400 `ValidationException`;
//! * a membership hangs off its fleet and a fleet off its farm, so listing under a farm or a
//!   fleet this emulator does not hold — never created, or deleted — is a 404
//!   `ResourceNotFoundException` naming the level that is missing, and a fleet with no
//!   members lists none.
//!
//! The memberships themselves are ARRANGED in the store the handlers read, so this suite
//! states the reporting rule on its own; what the operation that WRITES one stores is stated
//! in `fleet_members`, and `DisassociateMemberFromFleet` is still a scaffold under its own
//! issue. The behaviour under test is always driven through a request, over the same harness
//! (`farm_queue_job::Emulator`) and the same router the other suites use.

use serde_json::{json, Value};

use service_com_amazonaws_deadline_deadline::ops::types::{
    FleetMember, DEADLINE_PRINCIPAL_TYPE_VALUES, MEMBERSHIP_LEVEL_VALUES,
};

use crate::farm_queue_job::{absent_id, error_code, string_at, Emulator};
use crate::fleet::create_fleet;

/// Modelled `@range` bounds of `MaxResults`, the target of `maxResults`
/// (`range 1..100`, default 100), from
/// `smithy_query(query="operation", operation="ListFleetMembers")`.
const MIN_MAX_RESULTS: i64 = 1;
const MAX_MAX_RESULTS: i64 = 100;

/// Collection path of a fleet's members, from
/// `smithy_query(query="operation", operation="ListFleetMembers")`:
/// `GET /2023-10-12/farms/{farmId}/fleets/{fleetId}/members`.
fn members_path(farm_id: &str, fleet_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/fleets/{fleet_id}/members")
}

/// A well-formed `IdentityCenterPrincipalId` built from `index`, in the form WITHOUT the
/// identity-store prefix the modelled pattern makes optional
/// (`^([0-9a-f]{10}-|)[A-Fa-f0-9]{8}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{12}$`,
/// `len 1..47`, from `smithy_query(query="shape", shape="FleetMember")`).
fn bare_principal_id(index: usize) -> String {
    format!("{index:08x}-4a1b-4c2d-8e3f-{index:012x}")
}

/// The same principal, in the form WITH the ten-hex identity-store prefix the modelled
/// pattern also accepts — the longest the `len 1..47` bound allows.
fn prefixed_principal_id(index: usize) -> String {
    format!("d0e1f23456-{index:08x}-4a1b-4c2d-8e3f-{index:012x}")
}

/// A well-formed `IdentityStoreId` in the `^d-[0-9a-f]{10}$` form of the modelled pattern
/// (`smithy_query(query="shape", shape="IdentityStoreId")`).
const DIRECTORY_STORE_ID: &str = "d-0123456789";

/// A well-formed `IdentityStoreId` in the other form of the same pattern,
/// `^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`.
const UUID_STORE_ID: &str = "11112222-3333-4444-5555-666677778888";

/// The membership rows these tests arrange: one per pair of the modelled
/// `DeadlinePrincipalType` and `MembershipLevel` values, so every value of each enum the
/// model declares is carried through the list, each alternating the two forms the
/// `principalId` and `identityStoreId` patterns accept.
fn member_rows(farm_id: &str, fleet_id: &str) -> Vec<FleetMember> {
    let mut rows = Vec::new();
    for principal_type in DEADLINE_PRINCIPAL_TYPE_VALUES {
        for membership_level in MEMBERSHIP_LEVEL_VALUES {
            let index = rows.len();
            rows.push(FleetMember {
                farm_id: farm_id.to_string(),
                fleet_id: fleet_id.to_string(),
                principal_id: if index % 2 == 0 {
                    bare_principal_id(index)
                } else {
                    prefixed_principal_id(index)
                },
                principal_type: (*principal_type).to_string(),
                identity_store_id: if index % 3 == 0 {
                    DIRECTORY_STORE_ID.to_string()
                } else {
                    UUID_STORE_ID.to_string()
                },
                membership_level: (*membership_level).to_string(),
            });
        }
    }
    rows
}

/// Arrange `members` under `farm_id`/`fleet_id` in the very store the handlers read.
fn store_members(emulator: &Emulator, farm_id: &str, fleet_id: &str, members: &[FleetMember]) {
    let store = emulator.store();
    let mut held = store.lock();
    let fleet = held
        .fleet_mut(farm_id, fleet_id)
        .unwrap_or_else(|| panic!("expected {fleet_id} stored under {farm_id} in this emulator"));
    for member in members {
        fleet
            .members
            .insert(member.principal_id.clone(), member.clone());
    }
}

/// Every modelled member of a `FleetMember`, from
/// `smithy_query(query="shape", shape="FleetMember")`, as the wire form of a stored record.
fn member_json(member: &FleetMember) -> Value {
    json!({
        "farmId": member.farm_id,
        "fleetId": member.fleet_id,
        "principalId": member.principal_id,
        "principalType": member.principal_type,
        "identityStoreId": member.identity_store_id,
        "membershipLevel": member.membership_level,
    })
}

/// The `members` array of a successful `ListFleetMembers` answer.
fn members_of(case: &str, body: &Value) -> Vec<Value> {
    body["members"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a members list in {body}"))
        .clone()
}

/// The principal ids one unpaged `ListFleetMembers` for `fleet_id` reports, in the order
/// reported.
async fn listed_principals(
    emulator: &Emulator,
    case: &str,
    farm_id: &str,
    fleet_id: &str,
) -> Vec<String> {
    let (status, body) = emulator.get(&members_path(farm_id, fleet_id)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListFleetMembers to answer 200, got {status} with {body}"
    );
    members_of(case, &body)
        .iter()
        .map(|item| string_at(item, "principalId"))
        .collect()
}

/// Walk every page of `ListFleetMembers` for `fleet_id` at `max_results` and return the
/// principal ids in the order they were handed back.
async fn page_all(
    emulator: &Emulator,
    case: &str,
    farm_id: &str,
    fleet_id: &str,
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
            .get(&format!("{}{query}", members_path(farm_id, fleet_id)))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListFleetMembers to answer 200, got {status} with {body}"
        );
        let page = members_of(case, &body);
        assert!(
            page.len() as i64 <= max_results,
            "case {case:?}: expected at most {max_results} members on a page, got {}",
            page.len()
        );
        for item in &page {
            seen.push(string_at(item, "principalId"));
        }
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
async fn list_fleet_members_reports_every_stored_member_of_each_membership() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Membership farm").await;
    let fleet_id = create_fleet(&emulator, &farm_id, "Membership fleet").await;

    // The rule: the list reports what the fleet holds for each principal. The rows span
    // every value of both modelled enums and both forms of the two patterned ids.
    let rows = member_rows(&farm_id, &fleet_id);
    store_members(&emulator, &farm_id, &fleet_id, &rows);

    let (status, listed) = emulator.get(&members_path(&farm_id, &fleet_id)).await;
    assert_eq!(
        status, 200,
        "expected ListFleetMembers to answer 200, got {status} with {listed}"
    );
    let items = members_of("every stored member", &listed);
    assert_eq!(
        items.len(),
        rows.len(),
        "expected every stored member on the default page, got {listed}"
    );
    assert!(
        listed.get("nextToken").is_none(),
        "expected no nextToken once the list is exhausted, got {listed}"
    );

    for member in &rows {
        let case = format!("{} at {}", member.principal_type, member.membership_level);
        let item = items
            .iter()
            .find(|item| string_at(item, "principalId") == member.principal_id)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected {} in {listed}", member.principal_id)
            });
        assert_eq!(
            item,
            &member_json(member),
            "case {case:?}: expected the stored membership, got {item}"
        );
    }

    // The order is the order of the principal ids themselves, so it is the same on every
    // call — which is what lets a token name one place in the list.
    let mut want: Vec<String> = rows.iter().map(|row| row.principal_id.clone()).collect();
    want.sort();
    let reported: Vec<String> = items
        .iter()
        .map(|item| string_at(item, "principalId"))
        .collect();
    assert_eq!(
        reported, want,
        "expected the members in principal-id order {want:?}, got {reported:?}"
    );

    // A read does not change what the next reader sees.
    let (_, again) = emulator.get(&members_path(&farm_id, &fleet_id)).await;
    assert_eq!(
        again, listed,
        "a second ListFleetMembers answered differently, got {again}"
    );
}

#[tokio::test]
async fn list_fleet_members_pages_over_every_member_exactly_once() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Paging membership farm").await;
    let fleet_id = create_fleet(&emulator, &farm_id, "Paging membership fleet").await;
    let rows = member_rows(&farm_id, &fleet_id);
    store_members(&emulator, &farm_id, &fleet_id, &rows);
    let mut want: Vec<String> = rows.iter().map(|row| row.principal_id.clone()).collect();
    want.sort();

    // The rule: paging returns every member exactly once, in at most `maxResults` per
    // page, and stops handing back a token at the end. The rows are page sizes that divide
    // the set evenly, unevenly and exceed it, plus both published bounds of `maxResults`.
    let held = want.len() as i64;
    for max_results in [MIN_MAX_RESULTS, 2, 3, held, held + 1, MAX_MAX_RESULTS] {
        let case = format!("maxResults {max_results}");
        let seen = page_all(&emulator, &case, &farm_id, &fleet_id, max_results).await;
        let mut sorted = seen.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(
            sorted, want,
            "case {case:?}: expected every member exactly once, got {seen:?}"
        );
        // Paging order is stable, so the same walk at the same page size repeats itself.
        let again = page_all(&emulator, &case, &farm_id, &fleet_id, max_results).await;
        assert_eq!(
            again, seen,
            "case {case:?}: expected a stable paging order, got {again:?} after {seen:?}"
        );
    }

    // Every page size walks the set in one order: the order the default page reports.
    let default_order = listed_principals(&emulator, "default page", &farm_id, &fleet_id).await;
    for max_results in [MIN_MAX_RESULTS, 3, MAX_MAX_RESULTS] {
        let case = format!("order at maxResults {max_results}");
        let seen = page_all(&emulator, &case, &farm_id, &fleet_id, max_results).await;
        assert_eq!(
            seen, default_order,
            "case {case:?}: expected the same order as the unpaged list {default_order:?}, got \
             {seen:?}"
        );
    }
}

#[tokio::test]
async fn a_bad_paging_argument_is_refused() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Bounded membership farm").await;
    let fleet_id = create_fleet(&emulator, &farm_id, "Bounded membership fleet").await;
    let rows = member_rows(&farm_id, &fleet_id);
    store_members(&emulator, &farm_id, &fleet_id, &rows);

    // The rule: `maxResults` stays inside its modelled range, so a value outside it is a
    // 400 ValidationException rather than a page. The values AT the published bounds are
    // walked by the paging table above.
    for (case, max_results) in [
        ("one below the modelled minimum", MIN_MAX_RESULTS - 1),
        ("one above the modelled maximum", MAX_MAX_RESULTS + 1),
    ] {
        let (status, body) = emulator
            .get(&format!(
                "{}?maxResults={max_results}",
                members_path(&farm_id, &fleet_id)
            ))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected ListFleetMembers to answer 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {body}"
        );
    }

    // An unknown token is a client error, not an empty page: a well-formed principal id no
    // membership of this fleet holds, and a token that names nothing at all.
    for (case, token) in [
        ("a principal that is not a member", bare_principal_id(9999)),
        ("a token that names nothing", "not-a-token".to_string()),
    ] {
        let (status, body) = emulator
            .get(&format!(
                "{}?nextToken={token}",
                members_path(&farm_id, &fleet_id)
            ))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected ListFleetMembers to answer 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {body}"
        );
    }
}

#[tokio::test]
async fn list_fleet_members_reports_only_the_members_of_its_own_fleet() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Scoped membership farm").await;
    let other_farm = emulator.farm("Other membership farm").await;
    let left = create_fleet(&emulator, &farm_id, "Left membership fleet").await;
    let right = create_fleet(&emulator, &farm_id, "Right membership fleet").await;
    let empty = create_fleet(&emulator, &farm_id, "Empty membership fleet").await;
    let elsewhere = create_fleet(&emulator, &other_farm, "Elsewhere membership fleet").await;

    let left_rows = member_rows(&farm_id, &left);
    store_members(&emulator, &farm_id, &left, &left_rows);
    let right_rows = vec![FleetMember {
        farm_id: farm_id.clone(),
        fleet_id: right.clone(),
        principal_id: bare_principal_id(42),
        principal_type: DEADLINE_PRINCIPAL_TYPE_VALUES[0].to_string(),
        identity_store_id: UUID_STORE_ID.to_string(),
        membership_level: MEMBERSHIP_LEVEL_VALUES[0].to_string(),
    }];
    store_members(&emulator, &farm_id, &right, &right_rows);
    let elsewhere_rows = vec![FleetMember {
        farm_id: other_farm.clone(),
        fleet_id: elsewhere.clone(),
        principal_id: bare_principal_id(7),
        principal_type: DEADLINE_PRINCIPAL_TYPE_VALUES[1].to_string(),
        identity_store_id: DIRECTORY_STORE_ID.to_string(),
        membership_level: MEMBERSHIP_LEVEL_VALUES[1].to_string(),
    }];
    store_members(&emulator, &other_farm, &elsewhere, &elsewhere_rows);

    // The rule: a membership hangs off its fleet, so a list reports that fleet's members
    // and no other fleet's — a fleet holding none lists none.
    let cases: Vec<(&str, &String, &String, &[FleetMember])> = vec![
        ("the fleet holding every row", &farm_id, &left, &left_rows),
        ("the fleet holding one member", &farm_id, &right, &right_rows),
        ("a fleet holding no members", &farm_id, &empty, &[]),
        (
            "a fleet of another farm",
            &other_farm,
            &elsewhere,
            &elsewhere_rows,
        ),
    ];
    for (case, farm, fleet, expected) in cases {
        let mut listed = listed_principals(&emulator, case, farm, fleet).await;
        listed.sort();
        let mut want: Vec<String> = expected
            .iter()
            .map(|member| member.principal_id.clone())
            .collect();
        want.sort();
        assert_eq!(
            listed, want,
            "case {case:?}: expected exactly this fleet's members {want:?}, got {listed:?}"
        );
    }

    // A fleet is reached only through its own farm's path, so the farm that does not hold
    // it answers the 404 its own level names.
    let (status, body) = emulator.get(&members_path(&other_farm, &left)).await;
    assert_eq!(
        status, 404,
        "expected a fleet reached through the wrong farm to answer 404, got {status} with {body}"
    );

    // A list under a farm or a fleet this emulator does not hold names the missing level in
    // a 404 — whether it was never created or has been deleted.
    let doomed = create_fleet(&emulator, &farm_id, "Doomed membership fleet").await;
    let (status, body) = emulator
        .call(
            "DELETE",
            &format!("/2023-10-12/farms/{farm_id}/fleets/{doomed}"),
            None,
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "DeleteFleet: expected 200, got {status} with {body}"
    );
    let absent_farm = absent_id("farm", "0000000000000000000000000000000f");
    let never_created = absent_id("fleet", "0000000000000000000000000000000f");
    let cases: Vec<(&str, &String, &String, &str, &String)> = vec![
        (
            "a farm never created",
            &absent_farm,
            &left,
            "farm",
            &absent_farm,
        ),
        (
            "a fleet never created",
            &farm_id,
            &never_created,
            "fleet",
            &never_created,
        ),
        ("a deleted fleet", &farm_id, &doomed, "fleet", &doomed),
    ];
    for (case, farm, fleet, resource_type, resource_id) in cases {
        let (status, body) = emulator.get(&members_path(farm, fleet)).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected ListFleetMembers to answer 404, got {status} with {body}"
        );
        assert_eq!(
            (
                error_code(&body),
                string_at(&body, "resourceType"),
                string_at(&body, "resourceId"),
            ),
            (
                "ResourceNotFoundException".to_string(),
                resource_type.to_string(),
                resource_id.clone(),
            ),
            "case {case:?}: expected the 404 to name the missing level, got {body}"
        );
    }
}
