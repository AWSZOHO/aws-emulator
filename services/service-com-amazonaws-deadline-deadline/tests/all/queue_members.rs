// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the queue memberships of AWS Deadline Cloud:
//! `AssociateMemberToQueue`, `DisassociateMemberFromQueue` and `ListQueueMembers`.
//!
//! The rules under test:
//!
//! * a queue holds at most one membership per principal, and the membership is the level
//!   the association assigned to that principal: `ListQueueMembers` reports every
//!   membership the queue holds and nothing else, each one carrying the ids of the path it
//!   hangs off and the values its association stored;
//! * the association is `@idempotent` (`PUT .../members/{principalId}`), so assigning a
//!   level to a principal that already holds one re-assigns that one membership rather than
//!   adding a second record for the same principal;
//! * the disassociation is `@idempotent` too (`DELETE .../members/{principalId}`), and it
//!   asks for the end state "this principal holds no membership on this queue": it
//!   succeeds whether the principal held a membership, never held one, or the queue named
//!   holds none at all, and takes away no other principal's;
//! * a membership hangs off its own queue and a queue off its farm, so a membership of one
//!   queue is not reported under another, and an unheld farm or queue is a 404 naming the
//!   level that is missing on the calls that store or report a resource — the association
//!   and the list;
//! * paging hands back every membership exactly once in at most `maxResults` per page and
//!   stops handing back a token at the end; an unknown token, and a `maxResults` outside
//!   the modeled range, are both a 400 `ValidationException`;
//! * `ListQueues`'s `principalId` reports the queues that principal holds a membership on.
//!
//! The harness (`Emulator`) is the one `farm_queue_job` already drives the service with, so
//! every call goes through routing, deserialization, constraint validation, the handler and
//! serialization, exactly as the router does in production.

use serde_json::{json, Value};

use crate::farm_queue_job::{absent_id, error_code, string_at, Emulator};

/// Modeled `@range` bounds of `MaxResults`, the target of `maxResults`
/// (`range 1..100`, default 100), from
/// `smithy_query(query="operation", operation="ListQueueMembers")`.
const MIN_MAX_RESULTS: i64 = 1;
const MAX_MAX_RESULTS: i64 = 100;

/// Every value of the modeled `DeadlinePrincipalType`, from
/// `smithy_query(query="shape", shape="DeadlinePrincipalType")`: `USER`, `GROUP`.
const PRINCIPAL_TYPES: [&str; 2] = ["USER", "GROUP"];

/// Every value of the modeled `MembershipLevel`, from
/// `smithy_query(query="shape", shape="MembershipLevel")`: `VIEWER`, `CONTRIBUTOR`,
/// `OWNER`, `MANAGER`.
const MEMBERSHIP_LEVELS: [&str; 4] = ["VIEWER", "CONTRIBUTOR", "OWNER", "MANAGER"];

/// Collection path of the queue membership, from
/// `smithy_query(query="operation", operation="ListQueueMembers")`:
/// `GET /2023-10-12/farms/{farmId}/queues/{queueId}/members`.
fn members_path(farm_id: &str, queue_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/members")
}

/// Single-membership path, from
/// `smithy_query(query="operation", operation="AssociateMemberToQueue")`:
/// `PUT /2023-10-12/farms/{farmId}/queues/{queueId}/members/{principalId}`, which
/// `DisassociateMemberFromQueue` addresses with `DELETE`.
fn member_path(farm_id: &str, queue_id: &str, principal_id: &str) -> String {
    format!("{}/{principal_id}", members_path(farm_id, queue_id))
}

/// A principal id in the plain form of the modeled
/// `^([0-9a-f]{10}-|)[A-Fa-f0-9]{8}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{4}-[A-Fa-f0-9]{12}$`,
/// distinct per `n`.
fn principal_id(n: u32) -> String {
    format!("{n:08x}-1111-2222-3333-444444444444")
}

/// A principal id in the OTHER form the same pattern allows: the identity store's own
/// 10-hex prefix ahead of it.
fn prefixed_principal_id(n: u32) -> String {
    format!("0123456789-{}", principal_id(n))
}

/// An identity store id in the directory form of the modeled
/// `^d-[0-9a-f]{10}$|^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`.
const DIRECTORY_STORE_ID: &str = "d-0123456789";

/// An identity store id in the other form the same pattern allows.
const UUID_STORE_ID: &str = "12345678-1234-1234-1234-123456789012";

/// Assign `body`'s membership to `principal_id` on a queue, failing the test if the
/// association did not succeed.
async fn associate(
    emulator: &Emulator,
    case: &str,
    farm_id: &str,
    queue_id: &str,
    principal_id: &str,
    body: Value,
) {
    let (status, answered) = emulator
        .call(
            "PUT",
            &member_path(farm_id, queue_id, principal_id),
            Some(body),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected AssociateMemberToQueue to answer 200, got {status} with \
         {answered}"
    );
}

/// The `members` array of a successful `ListQueueMembers` answer.
async fn members_of(emulator: &Emulator, case: &str, farm_id: &str, queue_id: &str) -> Vec<Value> {
    let (status, body) = emulator.get(&members_path(farm_id, queue_id)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListQueueMembers to answer 200, got {status} with {body}"
    );
    body["members"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a members list in {body}"))
        .clone()
}

/// The principal ids one unpaged `ListQueueMembers` reports, in the order reported.
async fn listed_principals(
    emulator: &Emulator,
    case: &str,
    farm_id: &str,
    queue_id: &str,
) -> Vec<String> {
    members_of(emulator, case, farm_id, queue_id)
        .await
        .iter()
        .map(|item| string_at(item, "principalId"))
        .collect()
}

/// Walk every page of `ListQueueMembers` at `max_results` and return the principal ids in
/// the order they were handed back.
async fn page_all(
    emulator: &Emulator,
    case: &str,
    farm_id: &str,
    queue_id: &str,
    max_results: i64,
) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let query = match &token {
            Some(token) => format!("?maxResults={max_results}&nextToken={token}"),
            None => format!("?maxResults={max_results}"),
        };
        let (status, body) = emulator
            .get(&format!("{}{query}", members_path(farm_id, queue_id)))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListQueueMembers to answer 200, got {status} with {body}"
        );
        let page = body["members"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a members list in {body}"))
            .clone();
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

/// One row of the association table: the membership a call assigns, and the case it
/// stands for.
struct Assigned {
    case: &'static str,
    principal_id: String,
    principal_type: &'static str,
    membership_level: &'static str,
    identity_store_id: &'static str,
    /// The optional `identityCenterRegion` the association carries, left out where `None`.
    identity_center_region: Option<&'static str>,
}

impl Assigned {
    /// This row as the body `AssociateMemberToQueue` takes.
    fn body(&self) -> Value {
        let mut body = json!({
            "principalType": self.principal_type,
            "membershipLevel": self.membership_level,
            "identityStoreId": self.identity_store_id,
        });
        if let Some(region) = self.identity_center_region {
            body["identityCenterRegion"] = json!(region);
        }
        body
    }
}

#[tokio::test]
async fn a_queue_reports_the_membership_each_association_assigned() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Membership farm").await;
    let queue_id = emulator.queue(&farm_id, "Membership queue").await;

    assert!(
        listed_principals(&emulator, "before any association", &farm_id, &queue_id)
            .await
            .is_empty(),
        "expected a queue nobody is associated with to report no members"
    );

    // The rule: a read reports the membership its association stored. The rows span both
    // values of the modeled principal type, every value of the modeled membership level,
    // both forms the identity store id's pattern allows, both forms the principal id's
    // pattern allows, and the optional identity-center region present and absent.
    let cases: Vec<Assigned> = vec![
        Assigned {
            case: "a viewer, in the directory store",
            principal_id: principal_id(1),
            principal_type: "USER",
            membership_level: "VIEWER",
            identity_store_id: DIRECTORY_STORE_ID,
            identity_center_region: None,
        },
        Assigned {
            case: "a contributor group, store id as a uuid",
            principal_id: principal_id(2),
            principal_type: "GROUP",
            membership_level: "CONTRIBUTOR",
            identity_store_id: UUID_STORE_ID,
            identity_center_region: None,
        },
        Assigned {
            case: "an owner, with the identity center region named",
            principal_id: principal_id(3),
            principal_type: "USER",
            membership_level: "OWNER",
            identity_store_id: DIRECTORY_STORE_ID,
            identity_center_region: Some("us-west-2"),
        },
        Assigned {
            case: "a manager group, principal id carrying the store prefix",
            principal_id: prefixed_principal_id(4),
            principal_type: "GROUP",
            membership_level: "MANAGER",
            identity_store_id: UUID_STORE_ID,
            identity_center_region: Some("eu-central-1"),
        },
    ];

    for row in &cases {
        associate(
            &emulator,
            row.case,
            &farm_id,
            &queue_id,
            &row.principal_id,
            row.body(),
        )
        .await;
    }

    let listed = members_of(&emulator, "every association", &farm_id, &queue_id).await;
    assert_eq!(
        listed.len(),
        cases.len(),
        "expected one member per association, got {listed:?}"
    );
    for row in &cases {
        let case = row.case;
        let principal = &row.principal_id;
        let item = listed
            .iter()
            .find(|item| string_at(item, "principalId") == *principal)
            .unwrap_or_else(|| panic!("case {case:?}: expected {principal} in {listed:?}"));
        // Every member of `QueueMember`, from
        // `smithy_query(query="shape", shape="QueueMember")`: the two ids of the path the
        // membership hangs off, and the three values the association carried.
        assert_eq!(
            (
                string_at(item, "farmId"),
                string_at(item, "queueId"),
                string_at(item, "principalId"),
                string_at(item, "principalType"),
                string_at(item, "membershipLevel"),
                string_at(item, "identityStoreId"),
            ),
            (
                farm_id.clone(),
                queue_id.clone(),
                principal.clone(),
                row.principal_type.to_string(),
                row.membership_level.to_string(),
                row.identity_store_id.to_string(),
            ),
            "case {case:?}: expected the stored membership, got {item}"
        );
    }

    // A read does not change what the next reader sees.
    let again = members_of(&emulator, "a second read", &farm_id, &queue_id).await;
    assert_eq!(
        again, listed,
        "a second ListQueueMembers answered differently, got {again:?}"
    );
}

#[tokio::test]
async fn re_associating_a_principal_re_assigns_the_one_membership_it_holds() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Re-assigning farm").await;
    let queue_id = emulator.queue(&farm_id, "Re-assigning queue").await;
    let principal = principal_id(7);
    let untouched = principal_id(8);
    associate(
        &emulator,
        "the other principal",
        &farm_id,
        &queue_id,
        &untouched,
        json!({
            "principalType": "GROUP",
            "membershipLevel": "VIEWER",
            "identityStoreId": DIRECTORY_STORE_ID,
        }),
    )
    .await;

    // The rule: the principal is the identity of the membership, so each association of the
    // same principal re-assigns that one membership. The rows walk every modeled level in
    // turn — and the type and the store id change with them, so a re-assignment that kept a
    // stale value fails here too.
    for (index, level) in MEMBERSHIP_LEVELS.iter().enumerate() {
        let case = format!("re-assigned to {level}");
        let principal_type = PRINCIPAL_TYPES[index % PRINCIPAL_TYPES.len()];
        let store_id = if index % 2 == 0 {
            DIRECTORY_STORE_ID
        } else {
            UUID_STORE_ID
        };
        associate(
            &emulator,
            &case,
            &farm_id,
            &queue_id,
            &principal,
            json!({
                "principalType": principal_type,
                "membershipLevel": level,
                "identityStoreId": store_id,
            }),
        )
        .await;

        let listed = members_of(&emulator, &case, &farm_id, &queue_id).await;
        assert_eq!(
            listed.len(),
            2,
            "case {case:?}: expected one membership per principal, got {listed:?}"
        );
        let item = listed
            .iter()
            .find(|item| string_at(item, "principalId") == principal)
            .unwrap_or_else(|| panic!("case {case:?}: expected {principal} in {listed:?}"));
        assert_eq!(
            (
                string_at(item, "membershipLevel"),
                string_at(item, "principalType"),
                string_at(item, "identityStoreId"),
            ),
            (
                level.to_string(),
                principal_type.to_string(),
                store_id.to_string(),
            ),
            "case {case:?}: expected the re-assigned membership, got {item}"
        );
        // The other principal's membership is untouched by a re-assignment.
        let other = listed
            .iter()
            .find(|item| string_at(item, "principalId") == untouched)
            .unwrap_or_else(|| panic!("case {case:?}: expected {untouched} in {listed:?}"));
        assert_eq!(
            string_at(other, "membershipLevel"),
            "VIEWER",
            "case {case:?}: expected the other principal's level to stand, got {other}"
        );
    }
}

#[tokio::test]
async fn disassociating_takes_away_only_that_principals_membership() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Disassociating farm").await;
    let queue_id = emulator.queue(&farm_id, "Disassociating queue").await;

    let associated: Vec<String> = (10..14).map(principal_id).collect();
    for (index, principal) in associated.iter().enumerate() {
        associate(
            &emulator,
            "the set to take from",
            &farm_id,
            &queue_id,
            principal,
            json!({
                "principalType": PRINCIPAL_TYPES[index % PRINCIPAL_TYPES.len()],
                "membershipLevel": MEMBERSHIP_LEVELS[index % MEMBERSHIP_LEVELS.len()],
                "identityStoreId": DIRECTORY_STORE_ID,
            }),
        )
        .await;
    }

    // The rule: the disassociation asks for a queue the principal is not a member of, so it
    // succeeds whether or not the principal held a membership and takes away no other's.
    // The rows are a principal that holds one, the same one again once it holds none, a
    // principal in the other id form that never held one, and a plain one that never did.
    let never_associated = prefixed_principal_id(20);
    let also_never = principal_id(21);
    let mut live = associated.clone();
    let cases: Vec<(&str, String)> = vec![
        ("a principal that holds a membership", associated[0].clone()),
        ("the same principal a second time", associated[0].clone()),
        ("a principal that never held one", never_associated),
        ("another principal that never held one", also_never),
        ("a second principal that holds one", associated[2].clone()),
    ];
    for (case, principal) in &cases {
        let (status, body) = emulator
            .call(
                "DELETE",
                &member_path(&farm_id, &queue_id, principal),
                None,
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DisassociateMemberFromQueue to answer 200, got {status} \
             with {body}"
        );
        live.retain(|held| held != principal);
        let mut listed = listed_principals(&emulator, case, &farm_id, &queue_id).await;
        listed.sort();
        let mut want = live.clone();
        want.sort();
        assert_eq!(
            listed, want,
            "case {case:?}: expected only the memberships still held {want:?}, got {listed:?}"
        );
    }
}

#[tokio::test]
async fn a_membership_hangs_off_its_own_queue() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Scoping farm").await;
    let other_farm = emulator.farm("Other scoping farm").await;
    let queue_id = emulator.queue(&farm_id, "Scoping queue").await;
    let sibling = emulator.queue(&farm_id, "Sibling queue").await;
    let elsewhere = emulator.queue(&other_farm, "Queue of another farm").await;

    let principal = principal_id(30);
    associate(
        &emulator,
        "the only association",
        &farm_id,
        &queue_id,
        &principal,
        json!({
            "principalType": "USER",
            "membershipLevel": "OWNER",
            "identityStoreId": DIRECTORY_STORE_ID,
        }),
    )
    .await;

    // The rule: a membership is reached only through its own queue's path, so no other
    // queue reports it — not a sibling under the same farm, and not a queue of another farm.
    let cases: Vec<(&str, &String, &String, Vec<String>)> = vec![
        (
            "the queue the association named",
            &farm_id,
            &queue_id,
            vec![principal.clone()],
        ),
        (
            "a sibling queue of the same farm",
            &farm_id,
            &sibling,
            Vec::new(),
        ),
        (
            "a queue of another farm",
            &other_farm,
            &elsewhere,
            Vec::new(),
        ),
    ];
    for (case, farm, queue, want) in &cases {
        let listed = listed_principals(&emulator, case, farm, queue).await;
        assert_eq!(
            &listed, want,
            "case {case:?}: expected exactly this queue's memberships {want:?}, got {listed:?}"
        );
    }

    // Taking the membership away under another queue's path leaves the membership standing,
    // because that path addresses a membership that queue does not hold.
    let (status, body) = emulator
        .call(
            "DELETE",
            &member_path(&farm_id, &sibling, &principal),
            None,
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "expected the disassociation under the sibling queue to answer 200, got {status} with \
         {body}"
    );
    assert_eq!(
        listed_principals(&emulator, "after the sibling's delete", &farm_id, &queue_id).await,
        vec![principal.clone()],
        "expected the membership of the queue the association named to stand"
    );
}

#[tokio::test]
async fn an_unheld_level_of_the_path_is_refused_by_the_calls_that_name_a_resource() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Refusing farm").await;
    let principal = principal_id(40);

    let absent_farm = absent_id("farm", "00000000000000000000000000000001");
    let absent_queue = absent_id("queue", "00000000000000000000000000000002");
    let body = json!({
        "principalType": "USER",
        "membershipLevel": "VIEWER",
        "identityStoreId": DIRECTORY_STORE_ID,
    });

    // The rule: a membership hangs off its queue and a queue off its farm, so the calls
    // that store or report a resource name the level that is missing in a 404. The rows are
    // each level absent, over the association and the list; the disassociation asks for an
    // end state instead and is walked below.
    let cases: Vec<(&str, &String, &String, &str, &String)> = vec![
        (
            "a farm never created",
            &absent_farm,
            &absent_queue,
            "farm",
            &absent_farm,
        ),
        (
            "a queue never created under a farm that is held",
            &farm_id,
            &absent_queue,
            "queue",
            &absent_queue,
        ),
    ];
    for (case, farm, queue, resource_type, resource_id) in &cases {
        let calls: Vec<(&str, &str, String, Option<Value>)> = vec![
            (
                "AssociateMemberToQueue",
                "PUT",
                member_path(farm, queue, &principal),
                Some(body.clone()),
            ),
            (
                "ListQueueMembers",
                "GET",
                members_path(farm, queue),
                None,
            ),
        ];
        for (operation, method, path, payload) in calls {
            let (status, answered) = emulator.call(method, &path, payload, None).await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected {operation} to answer 404, got {status} with {answered}"
            );
            assert_eq!(
                (
                    error_code(&answered),
                    string_at(&answered, "resourceType"),
                    string_at(&answered, "resourceId"),
                ),
                (
                    "ResourceNotFoundException".to_string(),
                    resource_type.to_string(),
                    (*resource_id).clone(),
                ),
                "case {case:?}: expected {operation}'s 404 to name the level that is missing, \
                 got {answered}"
            );
        }

        // The disassociation reports the end state "this principal holds no membership on
        // this queue", which is where a farm or a queue this service holds nothing for
        // already stands, so it succeeds for the very paths the other two refuse.
        let (status, answered) = emulator
            .call(
                "DELETE",
                &member_path(farm, queue, &principal),
                None,
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DisassociateMemberFromQueue to answer 200, got {status} \
             with {answered}"
        );
    }

    // A deleted queue is refused the same way as one never created: nothing holds the
    // memberships of a queue that is gone.
    let doomed = emulator.queue(&farm_id, "Doomed queue").await;
    associate(
        &emulator,
        "the membership of the doomed queue",
        &farm_id,
        &doomed,
        &principal,
        body.clone(),
    )
    .await;
    let (status, answered) = emulator
        .call(
            "DELETE",
            &format!("/2023-10-12/farms/{farm_id}/queues/{doomed}"),
            None,
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "DeleteQueue: expected 200, got {status} with {answered}"
    );
    let (status, answered) = emulator.get(&members_path(&farm_id, &doomed)).await;
    assert_eq!(
        status, 404,
        "a deleted queue: expected ListQueueMembers to answer 404, got {status} with {answered}"
    );
    assert_eq!(
        string_at(&answered, "resourceId"),
        doomed,
        "a deleted queue: expected the 404 to name the queue, got {answered}"
    );
}

#[tokio::test]
async fn list_queue_members_pages_over_every_membership_exactly_once() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Paging farm").await;
    let queue_id = emulator.queue(&farm_id, "Paging queue").await;

    let mut want: Vec<String> = Vec::new();
    for index in 0..7u32 {
        let principal = if index % 2 == 0 {
            principal_id(100 + index)
        } else {
            prefixed_principal_id(100 + index)
        };
        associate(
            &emulator,
            "the set to page over",
            &farm_id,
            &queue_id,
            &principal,
            json!({
                "principalType": PRINCIPAL_TYPES[index as usize % PRINCIPAL_TYPES.len()],
                "membershipLevel": MEMBERSHIP_LEVELS[index as usize % MEMBERSHIP_LEVELS.len()],
                "identityStoreId": DIRECTORY_STORE_ID,
            }),
        )
        .await;
        want.push(principal);
    }
    want.sort();

    // The rule: paging returns every membership exactly once, in at most `maxResults` per
    // page, and stops handing back a token at the end. The rows are page sizes that divide
    // the set evenly, unevenly and exceed it, plus both published bounds of `maxResults`.
    for max_results in [MIN_MAX_RESULTS, 2, 3, 7, 50, MAX_MAX_RESULTS] {
        let case = format!("maxResults {max_results}");
        let seen = page_all(&emulator, &case, &farm_id, &queue_id, max_results).await;
        let mut sorted = seen.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(
            sorted, want,
            "case {case:?}: expected every membership exactly once, got {seen:?}"
        );
        // Paging order is stable, so the same walk at the same page size repeats itself.
        let again = page_all(&emulator, &case, &farm_id, &queue_id, max_results).await;
        assert_eq!(
            again, seen,
            "case {case:?}: expected a stable paging order, got {again:?} after {seen:?}"
        );
    }

    // Every page size walks the set in one order: the order the default page reports.
    let default_order = listed_principals(&emulator, "default page", &farm_id, &queue_id).await;
    for max_results in [MIN_MAX_RESULTS, 3, MAX_MAX_RESULTS] {
        let case = format!("order at maxResults {max_results}");
        let seen = page_all(&emulator, &case, &farm_id, &queue_id, max_results).await;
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
    let farm_id = emulator.farm("Bounded paging farm").await;
    let queue_id = emulator.queue(&farm_id, "Bounded paging queue").await;
    associate(
        &emulator,
        "the one membership",
        &farm_id,
        &queue_id,
        &principal_id(50),
        json!({
            "principalType": "USER",
            "membershipLevel": "VIEWER",
            "identityStoreId": DIRECTORY_STORE_ID,
        }),
    )
    .await;

    // The rule: `maxResults` stays inside its modeled range, so a value outside it is a 400
    // `ValidationException` rather than a page. The values AT the published bounds are
    // walked by the paging table above.
    for (case, max_results) in [
        ("one below the modeled minimum", MIN_MAX_RESULTS - 1),
        ("one above the modeled maximum", MAX_MAX_RESULTS + 1),
    ] {
        let (status, body) = emulator
            .get(&format!(
                "{}?maxResults={max_results}",
                members_path(&farm_id, &queue_id)
            ))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected ListQueueMembers to answer 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {body}"
        );
    }

    // An unknown token is a client error, not an empty page.
    let (status, body) = emulator
        .get(&format!(
            "{}?nextToken={}",
            members_path(&farm_id, &queue_id),
            principal_id(51)
        ))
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
async fn list_queues_reports_the_queues_a_principal_holds_a_membership_on() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Principal-filtered farm").await;
    let first = emulator.queue(&farm_id, "First queue").await;
    let second = emulator.queue(&farm_id, "Second queue").await;
    let third = emulator.queue(&farm_id, "Third queue").await;

    let both = principal_id(60);
    let one = principal_id(61);
    let none = principal_id(62);
    for (queue_id, principal, level) in [
        (&first, &both, "OWNER"),
        (&second, &both, "VIEWER"),
        (&second, &one, "CONTRIBUTOR"),
    ] {
        associate(
            &emulator,
            "the memberships to filter by",
            &farm_id,
            queue_id,
            principal,
            json!({
                "principalType": "USER",
                "membershipLevel": level,
                "identityStoreId": DIRECTORY_STORE_ID,
            }),
        )
        .await;
    }

    // The rule: `principalId` reports the queues that principal holds a membership on. The
    // rows are a principal that holds two, one that holds one, and one that holds none; the
    // third queue is in none of them, and an unfiltered list still reports all three.
    let cases: Vec<(&str, &String, Vec<String>)> = vec![
        (
            "a principal associated with two queues",
            &both,
            vec![first.clone(), second.clone()],
        ),
        (
            "a principal associated with one queue",
            &one,
            vec![second.clone()],
        ),
        (
            "a principal associated with no queue",
            &none,
            Vec::new(),
        ),
    ];
    for (case, principal, expected) in &cases {
        let (status, body) = emulator
            .get(&format!(
                "/2023-10-12/farms/{farm_id}/queues?principalId={principal}"
            ))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListQueues to answer 200, got {status} with {body}"
        );
        let mut listed: Vec<String> = body["queues"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a queues list in {body}"))
            .iter()
            .map(|item| string_at(item, "queueId"))
            .collect();
        listed.sort();
        let mut want = expected.clone();
        want.sort();
        assert_eq!(
            listed, want,
            "case {case:?}: expected exactly the queues the principal is a member of {want:?}, \
             got {listed:?}"
        );
    }

    let (status, body) = emulator
        .get(&format!("/2023-10-12/farms/{farm_id}/queues"))
        .await;
    assert_eq!(
        status, 200,
        "unfiltered: expected ListQueues to answer 200, got {status} with {body}"
    );
    let mut listed: Vec<String> = body["queues"]
        .as_array()
        .expect("a queues list")
        .iter()
        .map(|item| string_at(item, "queueId"))
        .collect();
    listed.sort();
    let mut want = vec![first, second, third];
    want.sort();
    assert_eq!(
        listed, want,
        "unfiltered: expected every queue of the farm {want:?}, got {listed:?}"
    );
}
